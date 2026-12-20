//! Account actions in the stock television preferences. Every mutation is scoped to the viewer
//! who opened the page, and the worker never substitutes another authenticated user.
use super::{api::Q, signed_in::SignedIn};
use crate::{catalog::ServerId, http::Method};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Root,
    Profile,
    QuickConnect,
    Display,
    Controls,
    Playback,
    Subtitles,
    Home,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Preferences {
    pub sid: ServerId,
    pub binding: (u32, u32),
    pub name: String,
    pub server: String,
    pub page: Page,
}

impl Preferences {
    pub(crate) fn write(&self, c: &mut nj_machine::machine::Canon) {
        c.u32(self.sid.raw().into())
            .str(&self.name)
            .str(&self.server)
            .u32(self.page as u32);
    }
}

/// These fields are kept on the private worker request only. They are never recorded or logged.
pub(crate) enum Request {
    Authorize(String),
    Password { current: String, new: String },
}

pub(crate) fn perform(preferences: &Preferences, request: Request) -> bool {
    let Ok(seat) = SignedIn::capture(preferences.sid) else {
        return false;
    };
    if seat.binding() != preferences.binding || !seat.is_current() {
        return false;
    }
    match request {
        Request::Authorize(code) => {
            if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
                return false;
            }
            let path = Q::new("/QuickConnect/Authorize")
                .s("code", &code)
                .s("userId", &seat.user)
                .build();
            seat.send(Method::Post, &path, None)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<bool>(&bytes).ok())
                .unwrap_or(false)
        }
        Request::Password { current, new } => {
            if new.is_empty() {
                return false;
            }
            let path = Q::new("/Users/Password").s("userId", &seat.user).build();
            let Ok(body) = serde_json::to_vec(
                &serde_json::json!({"CurrentPw":current,"NewPw":new,"ResetPassword":false}),
            ) else {
                return false;
            };
            seat.send(Method::Post, &path, Some(&body)).is_ok()
        }
    }
}
