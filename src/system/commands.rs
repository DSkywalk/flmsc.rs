//! Orders for the window that come from outside it.

use eframe::egui;
use std::sync::{Arc, Condvar, Mutex};

/// An order for the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Show the window, or bring it to the front.
    Raise,
    Quit,
}

/// Orders waiting, and how to wake up whoever attends them.
#[derive(Default)]
struct Inner {
    waiting: Mutex<Vec<Command>>,
    wake: Condvar,
    window: Mutex<Option<egui::Context>>,
    /// The thread that waits without a window.
    #[cfg(windows)]
    sleeper: Mutex<Option<super::messages::Sleeper>>,
}

/// Queue of orders, shared by everything that can send them.
#[derive(Clone, Default)]
pub struct Commands {
    inner: Arc<Inner>,
}

impl Commands {
    /// Sends an order.
    pub fn send(&self, command: Command) {
        self.inner.waiting.lock().unwrap().push(command);
        self.inner.wake.notify_all();
        #[cfg(windows)]
        if let Some(sleeper) = *self.inner.sleeper.lock().unwrap() {
            sleeper.wake();
        }
        self.repaint();
    }

    /// Makes the window draw itself again, if there is one.
    pub fn repaint(&self) {
        if let Some(window) = &*self.inner.window.lock().unwrap() {
            window.request_repaint();
        }
    }

    /// Changes the window that has to wake up when there are orders.
    pub fn set_window(&self, window: Option<egui::Context>) {
        *self.inner.window.lock().unwrap() = window;
    }

    /// Takes the orders that there are now.
    pub fn take(&self) -> Vec<Command> {
        std::mem::take(&mut *self.inner.waiting.lock().unwrap())
    }

    /// Waits until there is some order; used while there is no window.
    #[cfg(windows)]
    pub fn wait(&self) -> Vec<Command> {
        *self.inner.sleeper.lock().unwrap() = Some(super::messages::Sleeper::current());
        let orders = loop {
            let orders = self.take();
            if !orders.is_empty() {
                break orders;
            }
            // The icon next to the clock and the media keys go on working.
            super::messages::attend_next();
        };
        *self.inner.sleeper.lock().unwrap() = None;
        orders
    }

    /// Waits until there is some order; used while there is no window.
    #[cfg(not(windows))]
    pub fn wait(&self) -> Vec<Command> {
        let waiting = self.inner.waiting.lock().unwrap();
        let mut waiting = self.inner.wake.wait_while(waiting, |list| list.is_empty()).unwrap();
        std::mem::take(&mut *waiting)
    }
}
