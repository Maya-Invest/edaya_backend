//! Inbox ordering, page totals and message history.
use super::*;

impl<R: Threads> Conversations<'_, R> {
    fn summary(&self, row: Live, mut actions: Actions) -> Result<Summary> {
        if !self.destination_available(row.thread.destination)? {
            actions.reply = false;
            actions.reason = Some(UNAVAILABLE)
        }
        Ok(Summary {
            thread: row.thread,
            unread: row.unread,
            allowed_actions: actions,
        })
    }

    pub fn counts(&self) -> Result<Totals> {
        self.repo.thread_totals(&self.scope, &Query::default())
    }

    pub fn list(&self, mut q: Query) -> Result<Page> {
        let limit = q.limit.unwrap_or(25);
        q.search = q
            .search
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        if !(1..=100).contains(&limit)
            || q.search
                .as_ref()
                .is_some_and(|s| s.encode_utf16().count() > 200)
        {
            return Err(Error::Invalid("Invalid conversation query"));
        }
        let totals = self.repo.thread_totals(&self.scope, &q)?;
        let items = self
            .repo
            .threads(&self.scope, &q)?
            .into_iter()
            .map(|row| {
                let actions = policy::allowed(&self.scope, &row)?;
                self.summary(row, actions)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Page {
            items,
            total: totals.total,
            unread_count: totals.unread,
            limit,
            offset: q.offset,
        })
    }

    pub fn get(&self, q: DetailQuery) -> Result<Detail> {
        let limit = q.limit.unwrap_or(50);
        if !(1..=100).contains(&limit) || q.before_sequence == Some(0) {
            return Err(Error::Invalid("Invalid message range"));
        }
        let (row, actions) = self.find(&q.conversation_id)?;
        let conversation = self.summary(row, actions)?;
        let mut messages =
            self.repo
                .notes(&conversation.thread.id, q.before_sequence, limit + 1)?;
        let has_more = messages.len() > limit as usize;
        if has_more {
            messages.remove(0);
        }
        Ok(Detail {
            conversation,
            messages,
            has_more,
        })
    }
}
