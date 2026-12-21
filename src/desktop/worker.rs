use super::{Action, State};
use crate::{
    audio::{self, Request},
    engine::Engine,
    platform,
};
use rune::AppHandle;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Sender},
    thread,
};

pub(super) struct Job {
    pub request: Request,
    pub capture: Option<Action>,
    pub local: Option<PathBuf>,
}

pub(super) fn spawn(app: AppHandle<State>) -> Sender<Job> {
    let (send, receive) = mpsc::channel::<Job>();
    thread::spawn(move || {
        let mut engine = Engine::default();
        for Job {
            mut request,
            capture,
            local,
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
                engine.set_local(local);
                audio::run(&mut engine, &request, |event| {
                    let token = token.clone();
                    app.update(move |s, _| {
                        if s.current(&token) {
                            s.progress(event);
                        }
                    });
                })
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
