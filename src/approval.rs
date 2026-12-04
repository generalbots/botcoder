//! Per-call approval broker used by the permission engine.
//!
//! A tool that needs approval sends a request to the UI and awaits a decision.
//! "Always" is remembered for the session in memory only.

use std::collections::HashSet;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Once,
    Always,
    Deny,
}

pub struct ApprovalRequest {
    pub id: u64,
    pub category: String,
    pub subject: String,
    pub respond: oneshot::Sender<Choice>,
}

impl fmt::Debug for ApprovalRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApprovalRequest")
            .field("id", &self.id)
            .field("category", &self.category)
            .field("subject", &self.subject)
            .finish()
    }
}

impl ApprovalRequest {
    pub fn reply(self, choice: Choice) {
        let _ = self.respond.send(choice);
    }
}

pub struct Broker {
    tx: mpsc::UnboundedSender<ApprovalRequest>,
    next: AtomicU64,
    always: Mutex<HashSet<String>>,
}

impl Broker {
    pub fn new(tx: mpsc::UnboundedSender<ApprovalRequest>) -> Self {
        Self {
            tx,
            next: AtomicU64::new(1),
            always: Mutex::new(HashSet::new()),
        }
    }

    pub async fn ask(&self, category: &str, subject: &str) -> Choice {
        let key = format!("{category}:{subject}");
        if self
            .always
            .lock()
            .map(|set| set.contains(&key))
            .unwrap_or(false)
        {
            return Choice::Always;
        }

        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (respond, receiver) = oneshot::channel();
        let request = ApprovalRequest {
            id,
            category: category.to_string(),
            subject: subject.to_string(),
            respond,
        };

        if self.tx.send(request).is_err() {
            return Choice::Deny;
        }

        match receiver.await {
            Ok(Choice::Always) => {
                if let Ok(mut set) = self.always.lock() {
                    set.insert(key);
                }
                Choice::Always
            }
            Ok(choice) => choice,
            Err(_) => Choice::Deny,
        }
    }

    pub fn forget_all(&self) {
        if let Ok(mut set) = self.always.lock() {
            set.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn always_is_remembered() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let broker = Broker::new(tx);
        let mut ask = Box::pin(broker.ask("edit", "src/a.rs"));

        let request = loop {
            tokio::select! {
                request = rx.recv() => break request.unwrap(),
                _ = &mut ask => panic!("ask completed before a request arrived"),
            }
        };
        assert_eq!(request.category, "edit");
        request.reply(Choice::Always);
        assert_eq!(ask.await, Choice::Always);

        // The second request bypasses the UI and returns immediately.
        assert_eq!(broker.ask("edit", "src/a.rs").await, Choice::Always);
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn deny_is_returned() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let broker = Broker::new(tx);
        let handle = tokio::spawn(async move { broker.ask("shell", "rm -rf x").await });
        let request = rx.recv().await.unwrap();
        request.reply(Choice::Deny);
        assert_eq!(handle.await.unwrap(), Choice::Deny);
    }

    #[tokio::test]
    async fn closed_channel_denies() {
        let (tx, rx) = mpsc::unbounded_channel();
        drop(rx);
        let broker = Broker::new(tx);
        assert_eq!(broker.ask("edit", "x").await, Choice::Deny);
    }
}
