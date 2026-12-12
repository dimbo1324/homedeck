//! Backfill slots: at most `limit` chats download history at once, in arrival order. A chat
//! that holds a slot may enter again without waiting.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use tokio::sync::oneshot;

#[derive(Default)]
struct Inner {
    depth: HashMap<i64, u32>,
    waiters: VecDeque<(i64, oneshot::Sender<()>)>,
}

pub(crate) struct BackfillSlots {
    limit: usize,
    inner: RefCell<Inner>,
}

/// Dropping it gives the slot back.
pub(crate) struct SlotGuard {
    slots: Rc<BackfillSlots>,
    chat_id: i64,
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        self.slots.leave(self.chat_id);
    }
}

struct Ticket<'a> {
    slots: &'a Rc<BackfillSlots>,
    chat_id: i64,
    receiver: oneshot::Receiver<()>,
    done: bool,
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.receiver.close();
            if self.receiver.try_recv().is_ok() {
                self.slots.leave(self.chat_id);
            }
        }
    }
}

impl BackfillSlots {
    pub(crate) fn new(limit: usize) -> Rc<Self> {
        Rc::new(Self {
            limit: limit.max(1),
            inner: RefCell::new(Inner::default()),
        })
    }

    pub(crate) fn holders(&self) -> Vec<i64> {
        let mut holders: Vec<i64> = self.inner.borrow().depth.keys().copied().collect();
        holders.sort_unstable();
        holders
    }

    pub(crate) fn waiting(&self) -> Vec<i64> {
        self.inner
            .borrow()
            .waiters
            .iter()
            .map(|(chat, _)| *chat)
            .collect()
    }

    pub(crate) async fn acquire(self: &Rc<Self>, chat_id: i64) -> SlotGuard {
        let receiver = {
            let mut inner = self.inner.borrow_mut();
            if let Some(depth) = inner.depth.get_mut(&chat_id) {
                *depth += 1;
                None
            } else if inner.depth.len() < self.limit && inner.waiters.is_empty() {
                inner.depth.insert(chat_id, 1);
                None
            } else {
                let (sender, receiver) = oneshot::channel();
                inner.waiters.push_back((chat_id, sender));
                Some(receiver)
            }
        };
        if let Some(receiver) = receiver {
            let mut ticket = Ticket {
                slots: self,
                chat_id,
                receiver,
                done: false,
            };
            let _ = (&mut ticket.receiver).await;
            ticket.done = true;
        }
        SlotGuard {
            slots: Rc::clone(self),
            chat_id,
        }
    }

    fn leave(&self, chat_id: i64) {
        let mut inner = self.inner.borrow_mut();
        let Some(depth) = inner.depth.get_mut(&chat_id) else {
            return;
        };
        *depth -= 1;
        if *depth > 0 {
            return;
        }
        inner.depth.remove(&chat_id);
        while inner.depth.len() < self.limit {
            let Some((waiter, sender)) = inner.waiters.pop_front() else {
                break;
            };
            *inner.depth.entry(waiter).or_insert(0) += 1;
            if sender.send(()).is_err() {
                let entry = inner.depth.entry(waiter).or_insert(1);
                *entry -= 1;
                if *entry == 0 {
                    inner.depth.remove(&waiter);
                }
            }
        }
    }
}

/// One chat's claim on the shared slots, which it can give back and take again.
pub(crate) struct SlotHolder {
    slots: Rc<BackfillSlots>,
    chat_id: i64,
    guard: Option<SlotGuard>,
}

impl SlotHolder {
    pub(crate) fn new(slots: Rc<BackfillSlots>, chat_id: i64) -> Self {
        Self {
            slots,
            chat_id,
            guard: None,
        }
    }

    pub(crate) fn held(&self) -> bool {
        self.guard.is_some()
    }

    pub(crate) async fn acquire(&mut self) {
        if self.guard.is_none() {
            self.guard = Some(self.slots.acquire(self.chat_id).await);
        }
    }

    pub(crate) fn release(&mut self) {
        self.guard = None;
    }
}
