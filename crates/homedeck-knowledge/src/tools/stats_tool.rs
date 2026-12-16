use std::collections::BTreeMap;

use homedeck_ai::tools::{SourceRef, ToolContext, ToolOutput};
use serde_json::{Value, json};

use super::KnowledgeToolBox;
use super::format::{Line, Rendered, local_time, render, tokens};
use super::period_context;
use super::privacy;
use super::search_tool::{PeriodChoice, chats_of, choose_period, selectors, with_topics};
use crate::stats::{Bucket, GroupBy, StatsRequest, ThreadActivity};

const MAX_THREAD_ROWS: usize = 10;

fn group_by(arguments: &Value) -> Result<GroupBy, ToolOutput> {
    match arguments["group_by"].as_str() {
        None | Some("day") => Ok(GroupBy::Day),
        Some("week") => Ok(GroupBy::Week),
        Some("chat") => Ok(GroupBy::Chat),
        Some("topic") => Ok(GroupBy::Topic),
        Some("thread") => Ok(GroupBy::Thread),
        Some(_) => Err(ToolOutput::error(
            "group_by is one of day, week, chat, topic, thread",
        )),
    }
}

fn name(group_by: GroupBy) -> &'static str {
    match group_by {
        GroupBy::Day => "day",
        GroupBy::Week => "week",
        GroupBy::Chat => "chat",
        GroupBy::Topic => "topic",
        GroupBy::Thread => "thread",
    }
}

fn merged(lists: Vec<Vec<Bucket>>, group_by: GroupBy) -> Vec<Bucket> {
    let mut by_key: BTreeMap<String, Bucket> = BTreeMap::new();
    for bucket in lists.into_iter().flatten() {
        by_key
            .entry(bucket.key.clone())
            .and_modify(|known| known.count += bucket.count)
            .or_insert(bucket);
    }
    let mut buckets: Vec<Bucket> = by_key.into_values().collect();
    if !matches!(group_by, GroupBy::Day | GroupBy::Week) {
        buckets.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    }
    buckets
}

impl KnowledgeToolBox {
    pub(super) fn message_stats(&self, arguments: &Value, context: &mut ToolContext) -> ToolOutput {
        let group = match group_by(arguments) {
            Ok(group) => group,
            Err(output) => return output,
        };
        let query = arguments["query"].as_str().unwrap_or("").trim().to_string();
        let query = match with_topics(&query, arguments) {
            Ok(query) => query,
            Err(output) => return output,
        };
        let PeriodChoice {
            text: period_text,
            defaulted,
            resolved,
        } = match choose_period(arguments, context) {
            Ok(choice) => choice,
            Err(output) => return output,
        };
        let reader = match self.reader() {
            Ok(reader) => reader,
            Err(output) => return output,
        };
        let pctx = period_context(context);
        let mut total = 0;
        let mut lists = Vec::new();
        let mut threads: Vec<ThreadActivity> = Vec::new();
        let mut newest_only = None;
        for chat in selectors(&chats_of(arguments)) {
            let mut request = StatsRequest::new(&query);
            request.chat = chat;
            request.period = Some(&period_text);
            request.group_by = group;
            match reader.stats(&request, &pctx) {
                Ok(page) => {
                    total += page.total;
                    lists.push(page.buckets);
                    threads.extend(page.threads);
                    newest_only = newest_only.or(page.searched_only_newest);
                }
                Err(error) => return ToolOutput::error(format!("the count failed: {error}")),
            }
        }
        let buckets = merged(lists, group);
        threads.sort_by(|a, b| {
            b.messages
                .cmp(&a.messages)
                .then_with(|| (a.chat_id, a.thread_id).cmp(&(b.chat_id, b.thread_id)))
        });

        let mut text = String::new();
        if defaulted {
            text.push_str(&format!(
                "period defaulted to {period_text}; tell the user so\n"
            ));
        }
        text.push_str(&format!(
            "period: {} ({})\nmessages: {total}, grouped by {}\n",
            resolved.label,
            resolved.time_zone,
            name(group)
        ));
        if let Some(rows) = newest_only {
            text.push_str(&format!(
                "short query: only the newest {rows} messages were counted\n"
            ));
        }
        let mut spent = tokens(&text) + 24;
        let mut citations = Vec::new();
        let mut items = Vec::new();
        let mut lines: Vec<(String, Value, Option<SourceRef>)> = Vec::new();
        for bucket in &buckets {
            let label = privacy::label(&bucket.label);
            lines.push((
                format!("{label}: {}\n", bucket.count),
                json!({ "key": bucket.key, "label": label, "count": bucket.count }),
                None,
            ));
        }
        for thread in threads.iter().take(MAX_THREAD_ROWS) {
            let root = reader
                .context(&thread.chat_id.to_string(), thread.thread_id, 0, 0)
                .ok()
                .flatten()
                .and_then(|found| found.messages.into_iter().find(|m| m.is_target));
            let mut line = format!(
                "{} messages, {} to {}\n",
                thread.messages,
                local_time(context, thread.first.0),
                local_time(context, thread.last.0)
            );
            let mut item = json!({
                "chat_id": thread.chat_id,
                "thread_root": thread.thread_id,
                "messages": thread.messages,
            });
            let mut source = None;
            if let Some(root) = root {
                let Rendered {
                    text: rendered,
                    item: root_item,
                    source: root_source,
                } = render(
                    &Line {
                        chat_id: thread.chat_id,
                        msg_id: root.msg_id,
                        chat_title: Some(&thread.chat_title),
                        date: root.date.0,
                        sender_id: root.sender_id,
                        reply_to: root.reply_to,
                        text: &root.text,
                        deleted: root.deleted,
                        edited: root.edited,
                        marked: false,
                        thread: None,
                        also_in_chats: None,
                    },
                    context,
                );
                line.push_str(&rendered);
                item["root"] = root_item;
                source = Some(root_source);
            }
            lines.push((line, item, source));
        }
        let time_ordered = matches!(group, GroupBy::Day | GroupBy::Week);
        let order: Vec<usize> = if time_ordered {
            (0..lines.len()).rev().collect()
        } else {
            (0..lines.len()).collect()
        };
        let mut kept = Vec::new();
        for at in order {
            let cost = tokens(&lines[at].0);
            if !kept.is_empty() && spent + cost > context.output_tokens {
                break;
            }
            spent += cost;
            kept.push(at);
        }
        if time_ordered {
            kept.reverse();
        }
        let left_out = lines.len() - kept.len();
        for at in kept {
            text.push_str(&lines[at].0);
            items.push(lines[at].1.clone());
            citations.extend(lines[at].2.clone());
        }
        if left_out > 0 {
            text.push_str(&format!("{left_out} more rows not shown\n"));
        }
        if lines.is_empty() {
            text.push_str("nothing matched\n");
        }
        ToolOutput {
            text,
            structured: Some(json!({
                "period": {
                    "label": resolved.label,
                    "time_zone": resolved.time_zone,
                    "defaulted": defaulted,
                },
                "group_by": name(group),
                "total": total,
                "rows": items,
            })),
            is_error: false,
            citations,
        }
    }
}
