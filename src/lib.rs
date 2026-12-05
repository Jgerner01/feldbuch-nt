// Zweck:    Bibliothek des Feldbuchs: Daten, Berechnungen, Geräte und Oberfläche. Genutzt von feldbuch-nt.exe
//           (Windows, src/main.rs) und von der Android-App Feldbuch-Android. Alles Plattformabhängige
//           (serielle Ports, Dateidialoge, Töne, Passwörter) liegt in `plattform`.
// Hardware: Tachymeter über serielle Schnittstelle (Leica, Sokkia, Topcon), GNSS-Empfänger u-blox ZED-F9P
// Autor:    Johann Gerner

pub mod daten;
pub mod dxf;
pub mod gnss;
pub mod grundlagen;
pub mod gui;
pub mod plattform;
pub mod protokolle;
pub mod rechnen;
pub mod tachymeter;
pub mod update;

/// Fenstertitel beim Start.
pub const WINDOW_TITLE: &str = "Feldbuch";

/// Programm-Icon (Fenster und Info-Seite).
pub const APP_ICON: &[u8] = include_bytes!("../icons/app_icon.png");

/// Gemeinsame Einrichtung der Oberfläche (Bildlader, Bildschirmtastatur, Scrollbalken) und das Programm selbst.
pub fn starte_app(ctx: &eframe::egui::Context) -> gui::FeldbuchApp {
    egui_extras::install_image_loaders(ctx);
    gui::bildschirmtastatur::installiere(ctx);
    gui::stelle_scrollbalken_ein(ctx);
    plattform::richte_oberflaeche_ein(ctx);
    if gui::bildschirmfoto::modulfenster() {
        ctx.set_embed_viewports(true);
    }
    if let Some(zoom) = gui::bildschirmfoto::zoom() {
        ctx.set_zoom_factor(zoom);
    }
    gui::FeldbuchApp::neu()
}
