//! Penjaga yang membereskan sesuatu saat dibuang (drop), juga ketika pemiliknya
//! dibatalkan (timeout percobaan, worker berhenti) atau panik di tengah jalan.

use std::future::Future;
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio_util::task::TaskTracker;

/// Memperpanjang kunci rekaman secara berkala selama percobaan berjalan.
pub struct Heartbeat(JoinHandle<()>);

impl Heartbeat {
    pub fn spawn<F, Fut>(every: Duration, mut beat: F) -> Self
    where
        F: FnMut() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        Self(tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                beat().await;
            }
        }))
    }
}

/// Heartbeat terikat pada pemiliknya: ikut berhenti saat percobaan selesai, dibatalkan,
/// atau panik. Tanpa ini, percobaan yang panik meninggalkan heartbeat yang terus
/// memperpanjang kunci, dan rekamannya tidak pernah diambil ulang.
impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Pekerjaan bersih-bersih (mis. menghapus file di Gemini) yang harus tetap jalan
/// walau pemiliknya dibatalkan sebelum sempat menjalankannya sendiri.
pub struct Cleanup<F: Future<Output = ()> + Send + 'static> {
    work: Option<F>,
    tracker: TaskTracker,
}

/// Belum dijalankan lewat `run()` → serahkan ke `tracker` untuk dijalankan di latar.
/// Worker menunggu `tracker` kosong sebelum berhenti.
impl<F: Future<Output = ()> + Send + 'static> Drop for Cleanup<F> {
    fn drop(&mut self) {
        if let Some(work) = self.work.take() {
            self.tracker.spawn(work);
        }
    }
}

impl<F: Future<Output = ()> + Send + 'static> Cleanup<F> {
    pub fn new(tracker: &TaskTracker, work: F) -> Self {
        Self { work: Some(work), tracker: tracker.clone() }
    }

    /// Jalankan sekarang dan tunggu selesai (jalur normal).
    pub async fn run(mut self) {
        if let Some(work) = self.work.take() {
            work.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;

    #[tokio::test]
    async fn heartbeat_stops_when_owner_panics() {
        let beats = Arc::new(AtomicUsize::new(0));
        let counter = beats.clone();
        let owner = tokio::spawn(async move {
            let _heartbeat = Heartbeat::spawn(Duration::from_millis(5), move || {
                let counter = counter.clone();
                async move {
                    counter.fetch_add(1, SeqCst);
                }
            });
            tokio::time::sleep(Duration::from_millis(30)).await;
            panic!("percobaan panik");
        });
        assert!(owner.await.unwrap_err().is_panic());
        let after_panic = beats.load(SeqCst);
        assert!(after_panic > 0, "heartbeat tidak pernah berdetak");

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(beats.load(SeqCst), after_panic, "heartbeat masih jalan setelah pemiliknya panik");
    }

    fn counting(counter: &Arc<AtomicUsize>) -> impl Future<Output = ()> + Send + 'static {
        let counter = counter.clone();
        async move {
            counter.fetch_add(1, SeqCst);
        }
    }

    #[tokio::test]
    async fn cleanup_still_runs_when_owner_is_cancelled() {
        let tracker = TaskTracker::new();
        let done = Arc::new(AtomicUsize::new(0));
        let owner = async {
            let _cleanup = Cleanup::new(&tracker, counting(&done));
            std::future::pending::<()>().await;
        };
        assert!(tokio::time::timeout(Duration::from_millis(10), owner).await.is_err());

        tracker.close();
        tracker.wait().await;
        assert_eq!(done.load(SeqCst), 1);
    }

    #[tokio::test]
    async fn cleanup_run_inline_is_not_repeated() {
        let tracker = TaskTracker::new();
        let done = Arc::new(AtomicUsize::new(0));
        Cleanup::new(&tracker, counting(&done)).run().await;

        tracker.close();
        tracker.wait().await;
        assert_eq!(done.load(SeqCst), 1);
    }
}
