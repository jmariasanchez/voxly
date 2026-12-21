use super::{Action, State};
use crate::{
    audio::{self, Request},
    engine::Engine,
    platform,
};
use rune::AppHandle;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Sender},
    },
    thread,
};

pub(super) struct Job {
    pub request: Request,
    pub capture: Option<Action>,
    pub local: Option<PathBuf>,
    pub track: bool,
    pub clean: bool,
    pub sentence: usize,
    pub replay: Option<Arc<Mutex<crate::engine::Replay>>>,
}

pub(super) fn spawn(app: AppHandle<State>) -> Sender<Job> {
    let (send, receive) = mpsc::channel::<Job>();
    thread::spawn(move || {
        let mut engine = Engine::default();
        for Job {
            mut request,
            capture,
            local,
            track,
            clean,
            sentence,
            mut replay,
        } in receive
        {
            let token = request.control.clone();
            if token.stopped() {
                continue;
            }
            let result = (|| {
                match capture {
                    Some(Action::Selection) => request.text = platform::selection()?,
                    Some(Action::Clipboard) => request.text = platform::clipboard()?,
                    _ => (),
                }
                request.text = crate::documents::for_reading(request.text, clean)?;
                if track && !token.stopped() {
                    let dictionary = Arc::new(crate::prepare::Dictionary::load()?);
                    let _ = token.dictionary.set(dictionary.clone());
                    let mut book = super::Book::new(&request, local.clone(), dictionary);
                    if sentence > 0 {
                        let cursor = book.start_at(sentence).ok_or_else(|| {
                            anyhow::anyhow!(
                                "Saved sentence unavailable. Restart this book instead."
                            )
                        })?;
                        let _ = token.initial.set(cursor);
                    }
                    replay = Some(book.replay.clone());
                    let token = token.clone();
                    app.update(move |s, _| {
                        if s.current(&token) {
                            // Captures from other apps are private until explicitly revealed.
                            book.visible = matches!(s.source, "Reader" | "Library");
                            s.book = Some(book);
                        }
                    });
                }
                engine.set_local(local);
                // Only this serial worker takes the cache. Forgetting a reading
                // simply drops the UI's handle, even if cancellation is in flight.
                if let Some(cache) = &replay {
                    engine.replay = std::mem::take(&mut *cache.lock().unwrap());
                }
                let result = audio::run(&mut engine, &request, |event| {
                    let token = token.clone();
                    app.update(move |s, tx| {
                        if s.current(&token) {
                            s.advance(event, tx);
                        }
                    });
                });
                if let Some(cache) = replay {
                    *cache.lock().unwrap() = std::mem::take(&mut engine.replay);
                }
                result
            })();
            app.update(move |s, _| {
                if s.current(&token) {
                    s.finish(result);
                }
            });
        }
    });
    send
}
