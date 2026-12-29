use crate::Panel;
use gpui_kit::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use zackig_calc::{EvalContext, Outcome};
use zackig_core::QueryId;

struct Job {
    id: QueryId,
    input: String,
    precision: u8,
    cancelled: Arc<AtomicBool>,
}

/// One running evaluation and at most one waiting replacement.
pub(crate) struct Worker {
    sender: async_channel::Sender<Job>,
    cancellation: Option<Arc<AtomicBool>>,
}

impl Worker {
    pub fn start<F: Future<Output = Outcome> + Send + 'static>(
        cx: &mut Context<Panel>,
        evaluate: impl Fn(String, EvalContext) -> F + Clone + Send + 'static,
    ) -> Self {
        let (sender, receiver) = async_channel::bounded::<Job>(1);
        cx.spawn(async move |panel, cx| {
            while let Ok(job) = receiver.recv().await {
                if job.cancelled.load(Ordering::Relaxed) {
                    continue;
                }
                let evaluate = evaluate.clone();
                let outcome = cx
                    .background_executor()
                    .spawn(async move {
                        // Resolving the current local zone may read system files.
                        let context = EvalContext {
                            precision: job.precision,
                            cancelled: job.cancelled,
                            ..Default::default()
                        };
                        evaluate(job.input, context).await
                    })
                    .await;
                if panel
                    .update(cx, |panel, cx| panel.publish(job.id, outcome, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            sender,
            cancellation: None,
        }
    }

    pub fn submit(&mut self, id: QueryId, input: &str, precision: u8) {
        self.cancel();
        if input.is_empty() {
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.cancellation = Some(cancelled.clone());
        let _ = self.sender.force_send(Job {
            id,
            input: input.into(),
            precision,
            cancelled,
        });
    }

    pub fn cancel(&mut self) {
        if let Some(cancelled) = self.cancellation.take() {
            cancelled.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}
