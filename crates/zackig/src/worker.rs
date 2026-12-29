use crate::Panel;
use gpui_kit::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use zackig_calc::{BoundOperand, EvalContext, FormatOptions, Outcome, Value, format_value};
use zackig_core::{QueryId, Session};

struct Job {
    id: QueryId,
    input: String,
    ans: Option<Value>,
    prefix: Option<BoundOperand>,
    options: Arc<FormatOptions>,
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
                let (outcome, formats) = cx
                    .background_executor()
                    .spawn(async move {
                        // Resolving the current local zone may read system files.
                        let context = EvalContext {
                            ans: job.ans,
                            prefix: job.prefix,
                            precision: job.options.precision,
                            cancelled: job.cancelled,
                            ..Default::default()
                        };
                        let outcome = evaluate(job.input, context).await;
                        let formats = match &outcome {
                            Outcome::Value(value) => Some(format_value(value, &job.options)),
                            _ => None,
                        };
                        (outcome, formats)
                    })
                    .await;
                if panel
                    .update(cx, |panel, cx| panel.publish(job.id, outcome, formats, cx))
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

    pub fn submit(&mut self, id: QueryId, session: &Session, options: Arc<FormatOptions>) {
        self.cancel();
        let input = session.query();
        if input.is_empty() {
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.cancellation = Some(cancelled.clone());
        let _ = self.sender.force_send(Job {
            id,
            input: input.into(),
            ans: session.ans().cloned(),
            prefix: session.prefix().cloned(),
            options,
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
