//! Page to sign in, writing the user or importing it from Feishin; only the first time.

use crate::api::client::{ApiError, sign_in};
use crate::api::{Client, Session};
use crate::config;
use crate::system::feishin::{self, Profile};
use crate::ui::app::App;
use crate::ui::cards::{GAP, block};
use crate::ui::icons::Icon;
use crate::ui::kit::{
    Input, Look, button, clickable, focus_ring, icon_button, input, joined, labeled_input,
    paragraph, text,
};
use crate::ui::theme::*;
use eframe::egui::{Align2, Frame, Id, Key, Rect, ScrollArea, Ui, UiBuilder, pos2, vec2};

/// What is said when the server wants the password again.
pub(in crate::ui) const EXPIRED: &str =
    "La sesión ha caducado. Escribe la contraseña para volver a entrar.";

/// What is said when only the password of a user of Feishin is missing.
const NO_SESSION: &str = "Ya casi está. Escribe la contraseña de este usuario para entrar.";

/// Size of the card, without its margins.
const WIDTH: f32 = 368.0;
const PADDING: f32 = 40.0;

/// Height of a user of Feishin.
const PROFILE: f32 = 64.0;

/// What the user has written, and what is being done with it.
pub struct LoginForm {
    username: String,
    password: String,
    url: String,
    show_password: bool,
    busy: bool,
    /// What went wrong, or nothing.
    pub(in crate::ui) message: &'static str,
    /// Whether there are users of Feishin to import.
    has_feishin: bool,
    importing: bool,
    /// Users of Feishin to choose from; the form is hidden meanwhile.
    profiles: Vec<Profile>,
}

impl LoginForm {
    /// A form for a user that has to write the password. The first time nothing is known.
    pub(in crate::ui) fn new(url: &str, username: &str) -> Self {
        Self {
            username: username.into(),
            password: String::new(),
            url: url.into(),
            show_password: false,
            busy: false,
            message: "",
            has_feishin: feishin::is_installed(),
            importing: false,
            profiles: Vec::new(),
        }
    }
}

/// Gives a field the keyboard when it's shown, if it's the one to write in.
fn focus_if(field: Input<'_>, is_next: bool) -> Input<'_> {
    if is_next { field.focus() } else { field }
}

impl App {
    /// Draws the page.
    pub(in crate::ui) fn login_page(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.add_space(GAP);
            let all = ui.available_rect_before_wrap();
            let width = WIDTH + PADDING * 2.0;
            let corner = pos2(all.center().x - width / 2.0, all.top());
            let place = Rect::from_min_size(corner, vec2(width, all.height()));
            ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
                let card = Frame::new().fill(CARD_FILL).corner_radius(28.0).inner_margin(PADDING);
                card.show(ui, |ui| {
                    ui.set_width(WIDTH);
                    self.login_title(ui);
                    if self.login.profiles.is_empty() {
                        self.login_form(ui);
                    } else {
                        self.profile_list(ui);
                    }
                });
            });
            ui.add_space(GAP);
        });
    }

    /// Draws the logo and the name of the app.
    fn login_title(&mut self, ui: &mut Ui) {
        let logo = block(ui, 96.0);
        let logo = Rect::from_center_size(logo.center(), vec2(96.0, 96.0));
        self.images.logo(ui, logo, 24.0);
        ui.add_space(8.0);
        let title = block(ui, 18.0);
        text("FL.music").size(TITLE).weight(BOLD).paint(ui, title.center(), Align2::CENTER_CENTER);
        ui.add_space(16.0);
    }

    /// Draws the fields and the buttons.
    fn login_form(&mut self, ui: &mut Ui) {
        // The first field without text takes the keyboard.
        let form = &self.login;
        let known = [&form.url, &form.username].iter().take_while(|text| !text.is_empty()).count();
        let url = input(&mut self.login.url, "login-server").placeholder("http://servidor:4533");
        labeled_input(ui, "Servidor", focus_if(url, known == 0), LG);
        ui.add_space(16.0);
        let username = input(&mut self.login.username, "login-user");
        labeled_input(ui, "Usuario", focus_if(username, known == 1), LG);
        ui.add_space(16.0);
        let is_hidden = !self.login.show_password;
        let password = input(&mut self.login.password, "login-password").password(is_hidden);
        let password = focus_if(password, known == 2);
        labeled_input(ui, "Contraseña", password.margins(12.0, 48.0), LG);
        let bottom = ui.min_rect().right_bottom();
        let eye = Rect::from_center_size(bottom - vec2(25.0, 25.0), vec2(40.0, 40.0));
        let (icon, label) = if is_hidden {
            (Icon::Eye, "Mostrar contraseña")
        } else {
            (Icon::EyeOff, "Ocultar contraseña")
        };
        if icon_button(icon, label).show(ui, &mut self.images, eye) {
            self.login.show_password = is_hidden;
        }
        ui.add_space(16.0);
        if !self.login.message.is_empty() {
            let message = text(self.login.message).color(LOGIN_ERROR).weight(NORMAL);
            paragraph(ui, message.wrap(WIDTH, 4));
            ui.add_space(16.0);
        }

        let form = &self.login;
        let is_complete = !form.username.trim().is_empty()
            && !form.password.is_empty()
            && !form.url.trim().is_empty()
            && !form.importing;
        let place = block(ui, 50.0);
        let enter = button("Entrar", Look::Filled).size(50.0, LG);
        let enter = enter.enabled(is_complete).busy(form.busy);
        let is_confirmed = is_complete && !form.busy && ui.input(|input| input.key_pressed(Key::Enter));
        if enter.show(ui, &mut self.images, place) || is_confirmed {
            self.sign_in();
        }
        if self.login.has_feishin {
            ui.add_space(12.0);
            let place = block(ui, 50.0);
            let import = button("Importar de Feishin", Look::Default).icon(Icon::Download);
            let import = import.size(50.0, LG).enabled(!self.login.busy).busy(self.login.importing);
            if import.show(ui, &mut self.images, place) {
                self.import_feishin();
            }
        }
    }

    /// Draws the users of Feishin, to choose one.
    fn profile_list(&mut self, ui: &mut Ui) {
        paragraph(ui, text("Elige tu perfil de Feishin").weight(SEMIBOLD));
        ui.add_space(12.0);
        let mut chosen = None;
        for (index, profile) in self.login.profiles.iter().enumerate() {
            let rect = block(ui, PROFILE);
            let response = clickable(ui, rect, ("profile", index));
            let fill = if response.hovered() { SEGMENT } else { SURFACE };
            ui.painter().rect_filled(rect, 10.0, fill);
            let center = pos2(rect.left() + 28.0, rect.center().y);
            let icon = Rect::from_center_size(center, vec2(20.0, 20.0));
            self.images.icon(ui, icon, Icon::Artist, PRIMARY, false);
            let (left, width) = (icon.right() + 16.0, rect.right() - icon.right() - 32.0);
            let name = text(&profile.session.username).weight(SEMIBOLD).elide(width);
            name.paint(ui, pos2(left, center.y), Align2::LEFT_BOTTOM);
            let address = profile.session.url.split("://").last().unwrap_or_default();
            let server = text(joined(&[&profile.name, address])).size(SM).weight(NORMAL);
            let server = server.color(MUTED).elide(width);
            server.paint(ui, pos2(left, center.y + 1.0), Align2::LEFT_TOP);
            focus_ring(ui, &response, rect, 10.0);
            if response.clicked() {
                chosen = Some(index);
            }
            ui.add_space(8.0);
        }
        ui.add_space(4.0);
        let place = block(ui, 50.0);
        let back = button("Volver", Look::Subtle).size(50.0, LG);
        if back.show(ui, &mut self.images, place) {
            self.login.profiles.clear();
        } else if let Some(index) = chosen {
            let profile = self.login.profiles.swap_remove(index);
            self.login.profiles.clear();
            self.use_profile(profile);
        }
    }

    /// Looks for the users of Feishin. If there is only one, it's used.
    fn import_feishin(&mut self) {
        self.login.importing = true;
        self.login.message = "";
        self.spawn(feishin::profiles, |app, mut profiles| {
            app.login.importing = false;
            match profiles.len() {
                0 => app.login.message = "Feishin no tiene guardado ningún servidor Navidrome.",
                1 => app.use_profile(profiles.remove(0)),
                _ => app.login.profiles = profiles,
            }
        });
    }

    /// Signs in with a user of Feishin; the password is only asked for if its session has expired.
    fn use_profile(&mut self, profile: Profile) {
        let session = profile.session;
        self.login.url.clone_from(&session.url);
        self.login.username.clone_from(&session.username);
        self.login.password.clear();
        if session.token.is_empty() || session.hash.is_empty() {
            self.ask_password();
            return;
        }
        self.login.importing = true;
        self.spawn(
            move || {
                let client = Client::new(session, String::new);
                // Any request tells whether the session is good, and renews it.
                client.native("GET", "genre?_start=0&_end=1", None).map(|_| client.session())
            },
            |app, session| match session {
                Ok(session) => {
                    config::save_session(&session);
                    app.resume(session);
                }
                Err(error) => {
                    eprintln!("The session of Feishin can't be used: {error}");
                    app.login.importing = false;
                    if error == ApiError::Unauthorized {
                        app.ask_password();
                    } else {
                        app.login.message = "No se ha podido conectar con el servidor de Feishin.";
                    }
                }
            },
        );
    }

    /// Asks for the password of the user of Feishin written in the form.
    fn ask_password(&mut self) {
        self.login.message = NO_SESSION;
        self.ctx.memory_mut(|memory| memory.request_focus(Id::unique("login-password")));
    }

    /// Asks the server to accept the user.
    fn sign_in(&mut self) {
        self.login.busy = true;
        self.login.message = "";
        let form = &self.login;
        let (url, username) = (form.url.clone(), form.username.trim().to_owned());
        let password = form.password.clone();
        self.spawn(
            move || {
                let session: Result<Session, _> = sign_in(&url, &username, &password);
                (session, password)
            },
            |app, (session, password)| match session {
                Ok(session) => app.enter(session, password),
                Err(error) => {
                    eprintln!("Sign in failed: {error}");
                    app.login.busy = false;
                    app.login.message =
                        "No se ha podido entrar. Revisa el servidor, el usuario, la contraseña y la conexión.";
                }
            },
        );
    }
}
