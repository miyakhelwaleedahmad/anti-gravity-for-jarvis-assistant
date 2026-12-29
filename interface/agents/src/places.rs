//! Places to work, and places at the models: only so many at once. Who is more
//! important goes first, and then who came first (`core/agents/semaphore.ts`).

use std::cmp::Reverse;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::oneshot;

type Order = (Reverse<u8>, u64);

#[derive(Default)]
struct Line {
    taken: usize,
    count: u64,
    waiting: Vec<(Order, oneshot::Sender<Place>)>,
}

pub struct Places {
    pub all: usize,
    line: Mutex<Line>,
}

/// Given back when it is dropped.
pub struct Place(Arc<Places>);

impl Places {
    pub fn new(all: usize) -> Arc<Self> {
        Arc::new(Self {
            all,
            line: Mutex::default(),
        })
    }

    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many are taken, and how many wait.
    pub fn now(&self) -> (usize, usize) {
        let line = self.line();
        let waiting = line.waiting.iter().filter(|(_, tell)| !tell.is_closed()).count();
        (line.taken, waiting)
    }

    pub async fn take(self: &Arc<Self>, priority: u8) -> Place {
        let turn = {
            let mut line = self.line();
            if line.taken < self.all && line.waiting.is_empty() {
                line.taken += 1;
                return Place(self.clone());
            }
            let (tell, turn) = oneshot::channel();
            line.count += 1;
            let order = (Reverse(priority), line.count);
            line.waiting.push((order, tell));
            turn
        };
        match turn.await {
            Ok(place) => place,
            // Nobody drops a waiting one without giving it a place.
            Err(_) => std::future::pending().await,
        }
    }

    fn next(self: &Arc<Self>) {
        loop {
            let tell = {
                let mut line = self.line();
                line.waiting.retain(|(_, tell)| !tell.is_closed());
                let first = (0..line.waiting.len()).min_by_key(|i| line.waiting[*i].0);
                let Some(first) = first.filter(|_| line.taken < self.all) else {
                    return;
                };
                line.taken += 1;
                line.waiting.swap_remove(first).1
            };
            // Whoever is gone meanwhile drops the place, and that calls the next one.
            if tell.send(Place(self.clone())).is_err() {
                return;
            }
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.line().taken -= 1;
        self.0.next();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test(start_paused = true)]
    async fn the_more_important_goes_first_and_who_leaves_takes_no_place() {
        let places = Places::new(1);
        let first = places.take(5).await;
        let come = Arc::new(Mutex::new(Vec::new()));
        for (name, priority) in [("low", 1), ("usual", 5), ("later", 5), ("high", 9)] {
            let (places, come) = (places.clone(), come.clone());
            tokio::spawn(async move {
                let _place = places.take(priority).await;
                come.lock().unwrap().push(name);
                tokio::time::sleep(Duration::from_secs(1)).await;
            });
            tokio::task::yield_now().await;
        }
        let left = tokio::spawn({
            let places = places.clone();
            async move { drop(places.take(10).await) }
        });
        tokio::task::yield_now().await;
        assert_eq!(places.now(), (1, 5));
        left.abort();
        let _ = left.await;
        assert_eq!(places.now(), (1, 4));
        drop(first);
        tokio::time::sleep(Duration::from_secs(9)).await;
        assert_eq!(*come.lock().unwrap(), ["high", "usual", "later", "low"]);
        assert_eq!(places.now(), (0, 0));
    }
}
