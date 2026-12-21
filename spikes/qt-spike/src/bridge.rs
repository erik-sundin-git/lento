// SPDX-License-Identifier: GPL-3.0-or-later
//! S2: a Rust QObject with a property, a signal and an invokable that starts a worker
//! thread which posts results back to the Qt thread through `CxxQtThread`.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(i32, counter)]
        #[qproperty(QString, status)]
        type Backend = super::BackendRust;

        /// Start a worker that posts `steps` progress updates, then emits `work_done`.
        #[qinvokable]
        #[cxx_name = "startWork"]
        fn start_work(self: Pin<&mut Backend>, steps: i32);

        #[qsignal]
        #[cxx_name = "workDone"]
        fn work_done(self: Pin<&mut Backend>, total: i32);
    }

    impl cxx_qt::Threading for Backend {}
}

use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

#[derive(Default)]
pub struct BackendRust {
    counter: i32,
    status: QString,
    running: bool,
}

impl qobject::Backend {
    pub fn start_work(mut self: Pin<&mut Self>, steps: i32) {
        if self.rust().running {
            return;
        }
        self.as_mut().rust_mut().running = true;
        self.as_mut().set_counter(0);
        self.as_mut().set_status(QString::from("working"));
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let mut acc: u64 = 0;
            for i in 1..=steps {
                // Some real work between posts.
                for k in 0..2_000u64 {
                    acc = acc.wrapping_mul(6364136223846793005).wrapping_add(k);
                }
                qt.queue(move |mut o| {
                    let c = *o.counter() + 1;
                    o.as_mut().set_counter(c);
                    debug_assert_eq!(c, i);
                })
                .expect("queue");
            }
            qt.queue(move |mut o| {
                o.as_mut().rust_mut().running = false;
                o.as_mut().set_status(QString::from(&format!("done ({acc:x})")));
                let total = *o.counter();
                o.work_done(total);
            })
            .expect("queue");
        });
    }
}
