use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::worker::ChatWorker;

/// The workers of the chats in the library, by chat id. A chat that is not here has no
/// worker, and its events are dropped.
pub(crate) struct Registry<G> {
    chats: RefCell<BTreeMap<i64, Rc<ChatWorker<G>>>>,
}

impl<G> Default for Registry<G> {
    fn default() -> Self {
        Self {
            chats: RefCell::new(BTreeMap::new()),
        }
    }
}

impl<G> Registry<G> {
    pub(crate) fn add(&self, worker: Rc<ChatWorker<G>>) {
        self.chats.borrow_mut().insert(worker.chat.chat_id, worker);
    }

    pub(crate) fn remove(&self, chat_id: i64) -> Option<Rc<ChatWorker<G>>> {
        self.chats.borrow_mut().remove(&chat_id)
    }

    pub(crate) fn get(&self, chat_id: i64) -> Option<Rc<ChatWorker<G>>> {
        self.chats.borrow().get(&chat_id).cloned()
    }

    pub(crate) fn all(&self) -> Vec<Rc<ChatWorker<G>>> {
        self.chats.borrow().values().cloned().collect()
    }

    pub(crate) fn len(&self) -> usize {
        self.chats.borrow().len()
    }
}
