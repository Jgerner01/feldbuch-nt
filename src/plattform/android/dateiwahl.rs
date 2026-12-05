// Zweck:    Dateiauswahl im Programm (Android hat keinen blockierenden Dateidialog). Gleiche Bedienschnittstelle
//           wie der Windows-Dialog (`Dateidialog`), aber nicht blockierend: Der erste Aufruf öffnet die Auswahl
//           und liefert `None`. Ist sie fertig, meldet `dateiwahl_fertig(titel)` dies dem Aufrufer, der den
//           Dialog erneut aufruft und dann den gewählten Pfad erhält.
// Hardware: Android-Gerät (App-Speicher Android/data/<Paket>/files, per USB vom PC erreichbar)
// Autor:    Johann Gerner

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Höhe einer Listenzeile [Punkte] (fingertauglich).
const ZEILE: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Art {
    Oeffnen,
    Speichern,
    Ordner,
}

/// Beschreibung eines Dialogs (Bausteine wie beim Windows-Dialog).
#[derive(Clone, Debug, Default)]
pub struct Dateidialog {
    titel: String,
    filter: Vec<(String, Vec<String>)>,
    ordner: Option<PathBuf>,
    dateiname: String,
}

/// Geöffnete Auswahl.
struct Auswahl {
    art: Art,
    dialog: Dateidialog,
    ordner: PathBuf,
    filter: usize,
    name: String,
    neuer_ordner: Option<String>,
    fehler: String,
}

#[derive(Default)]
struct Zustand {
    offen: Option<Auswahl>,
    /// Ergebnis (Art, Titel, Pfad) und Bildnummer, in der es entstand
    ergebnis: Option<(Art, String, PathBuf, u64)>,
    /// Die Auswahl wurde in diesem Bild geöffnet: auslösenden Knopf merken
    neu: bool,
    /// Knopf (Kennung, Tippstelle), der die Auswahl geöffnet hat
    ausloeser: Option<(egui::Id, egui::Pos2)>,
    /// Nach der Auswahl wird dieser Knopf noch einmal getippt; der Aufrufer holt dann das Ergebnis ab
    wiederholen: Option<(egui::Id, egui::Pos2)>,
}

static ZUSTAND: Mutex<Zustand> = Mutex::new(Zustand { offen: None, ergebnis: None, neu: false, ausloeser: None, wiederholen: None });

fn zustand() -> std::sync::MutexGuard<'static, Zustand> {
    ZUSTAND.lock().unwrap_or_else(|e| e.into_inner())
}

/// Liegt ein Ergebnis für den Dialog mit diesem Titel bereit? Dann den Dialog erneut aufrufen.
pub fn dateiwahl_fertig(titel: &str) -> bool {
    zustand().ergebnis.as_ref().is_some_and(|(_, t, _, _)| t == titel)
}

impl Dateidialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_title(mut self, titel: impl Into<String>) -> Self {
        self.titel = titel.into();
        self
    }

    pub fn add_filter(mut self, name: impl Into<String>, endungen: &[impl ToString]) -> Self {
        self.filter.push((name.into(), endungen.iter().map(|e| e.to_string().to_lowercase()).collect()));
        self
    }

    pub fn set_directory(mut self, ordner: impl AsRef<Path>) -> Self {
        self.ordner = Some(ordner.as_ref().to_path_buf());
        self
    }

    pub fn set_file_name(mut self, name: impl Into<String>) -> Self {
        self.dateiname = name.into();
        self
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        self.anfrage(Art::Oeffnen)
    }

    pub fn save_file(self) -> Option<PathBuf> {
        self.anfrage(Art::Speichern)
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        self.anfrage(Art::Ordner)
    }

    /// Liefert ein bereitliegendes Ergebnis oder öffnet die Auswahl.
    fn anfrage(self, art: Art) -> Option<PathBuf> {
        let mut z = zustand();
        if z.ergebnis.as_ref().is_some_and(|(a, t, _, _)| *a == art && *t == self.titel) {
            return z.ergebnis.take().map(|(_, _, p, _)| p);
        }
        if z.offen.is_none() && z.ergebnis.is_none() {
            let start = self
                .ordner
                .clone()
                .filter(|o| o.is_dir() && innerhalb_wurzel(o))
                .unwrap_or_else(|| super::speicher_wurzeln().first().map_or_else(super::projekt_basis, |(_, p)| p.clone()));
            let name = self.dateiname.clone();
            z.offen = Some(Auswahl { art, dialog: self, ordner: start, filter: 0, name, neuer_ordner: None, fehler: String::new() });
            z.neu = true;
        }
        None
    }
}

/// Liegt der Ordner unter einem der freigegebenen Speicherorte?
fn innerhalb_wurzel(ordner: &Path) -> bool {
    super::speicher_wurzeln().iter().any(|(_, w)| ordner.starts_with(w))
}

/// Passt die Datei zum gewählten Filter?
fn passt(auswahl: &Auswahl, pfad: &Path) -> bool {
    let Some((_, endungen)) = auswahl.dialog.filter.get(auswahl.filter) else { return true };
    if endungen.iter().any(|e| e == "*") {
        return true;
    }
    let endung = pfad.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    endungen.contains(&endung)
}

/// Ordner und Dateien des aktuellen Ordners, Ordner zuerst, jeweils alphabetisch.
fn eintraege(auswahl: &Auswahl) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut ordner = Vec::new();
    let mut dateien = Vec::new();
    if let Ok(liste) = std::fs::read_dir(&auswahl.ordner) {
        for e in liste.flatten() {
            let p = e.path();
            if p.is_dir() {
                ordner.push(p);
            } else if auswahl.art != Art::Ordner && passt(auswahl, &p) {
                dateien.push(p);
            }
        }
    }
    let schluessel = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    ordner.sort_by_key(schluessel);
    dateien.sort_by_key(schluessel);
    (ordner, dateien)
}

/// Zeichnet die Auswahl (falls offen) als Vollbild über allem anderen. Am Ende jedes Bildes aufrufen.
pub(super) fn zeige(ctx: &egui::Context, flaeche: egui::Rect) {
    let bild = ctx.cumulative_pass_nr();
    let mut z = zustand();
    // Nicht abgeholte Ergebnisse verfallen (der Aufrufer ist inzwischen geschlossen)
    if z.ergebnis.as_ref().is_some_and(|(_, _, _, b)| bild > b + 2) {
        z.ergebnis = None;
    }
    if std::mem::take(&mut z.neu) {
        let knopf = ctx.interaction_snapshot(|s| s.clicked);
        let stelle = ctx.input(|i| i.pointer.interact_pos());
        z.ausloeser = knopf.zip(stelle);
    }
    let Some(auswahl) = z.offen.as_mut() else { return };
    let groesse = flaeche.size() - egui::vec2(24.0, 24.0);
    // Modal: sperrt die Bedienung dahinter
    let fertig = egui::Modal::new(egui::Id::unique("dateiwahl"))
        .frame(egui::Frame::window(&ctx.global_style()).corner_radius(0))
        .show(ctx, |ui| {
            ui.set_min_size(groesse);
            ui.set_max_size(groesse);
            inhalt(ui, auswahl)
        })
        .inner;
    if let Some(ergebnis) = fertig {
        let auswahl = z.offen.take();
        let ausloeser = z.ausloeser.take();
        if let (Some(pfad), Some(a)) = (ergebnis, auswahl) {
            z.ergebnis = Some((a.art, a.dialog.titel, pfad, bild));
            z.wiederholen = ausloeser;
        }
        ctx.request_repaint();
    }
}

/// Bricht eine offene Auswahl ab (Zurück-Taste). `false`, wenn keine offen war.
pub(super) fn abbrechen() -> bool {
    let mut z = zustand();
    if z.offen.take().is_none() {
        return false;
    }
    z.ausloeser = None;
    true
}

/// Tippt nach der Auswahl den auslösenden Knopf noch einmal an (Eingabe des nächsten Bildes), damit der Aufrufer
/// den Dialog erneut aufruft und den Pfad erhält. Nur wenn der Knopf noch an derselben Stelle steht; sonst
/// (z. B. Menü inzwischen zu) verfällt das Ergebnis, statt etwas anderes anzutippen.
pub(super) fn wiederhole_klick(ctx: &egui::Context, eingabe: &mut egui::RawInput) {
    let mut z = zustand();
    let Some((knopf, stelle)) = z.wiederholen.take() else { return };
    if !ctx.read_response(knopf).is_some_and(|r| r.rect.contains(stelle)) {
        log::warn!("Dateiauswahl: auslösender Knopf nicht mehr sichtbar, Ergebnis verworfen");
        z.ergebnis = None;
        return;
    }
    // Ergebnis gilt ab jetzt zwei weitere Bilder
    if let Some(e) = z.ergebnis.as_mut() {
        e.3 = ctx.cumulative_pass_nr();
    }
    let button = |pressed| egui::Event::PointerButton {
        pos: stelle,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    eingabe.events.extend([egui::Event::PointerMoved(stelle), button(true), button(false)]);
}

/// Inhalt der Auswahl; `Some(None)` = abgebrochen, `Some(Some(p))` = gewählt.
fn inhalt(ui: &mut egui::Ui, a: &mut Auswahl) -> Option<Option<PathBuf>> {
    let mut fertig = None;
    let titel = if a.dialog.titel.is_empty() {
        match a.art {
            Art::Oeffnen => "Datei öffnen",
            Art::Speichern => "Datei speichern",
            Art::Ordner => "Ordner wählen",
        }
    } else {
        &a.dialog.titel
    };
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::new("✕ Abbrechen").min_size(egui::vec2(110.0, ZEILE))).clicked() {
            fertig = Some(None);
        }
        ui.heading(titel);
    });
    ui.separator();
    // Speicherorte und übergeordneter Ordner
    ui.horizontal_wrapped(|ui| {
        for (name, wurzel) in super::speicher_wurzeln() {
            if ui.add(egui::Button::new(format!("🗁 {name}")).min_size(egui::vec2(0.0, ZEILE))).clicked() {
                a.ordner = wurzel;
            }
        }
        let oben = a.ordner.parent().map(Path::to_path_buf).filter(|p| innerhalb_wurzel(p));
        if ui.add_enabled(oben.is_some(), egui::Button::new("⬆ Übergeordnet").min_size(egui::vec2(0.0, ZEILE))).clicked()
            && let Some(p) = oben
        {
            a.ordner = p;
        }
        if ui.add(egui::Button::new("+ Neuer Ordner").min_size(egui::vec2(0.0, ZEILE))).clicked() {
            a.neuer_ordner = Some(String::new());
        }
    });
    ui.label(egui::RichText::new(a.ordner.display().to_string()).small());
    if let Some(mut name) = a.neuer_ordner.take() {
        let mut anlegen = false;
        ui.horizontal(|ui| {
            ui.label("Ordnername:");
            ui.text_edit_singleline(&mut name);
            anlegen = ui.button("Anlegen").clicked() && !name.trim().is_empty();
        });
        if anlegen {
            let neu = a.ordner.join(name.trim());
            match std::fs::create_dir_all(&neu) {
                Ok(()) => a.ordner = neu,
                Err(e) => {
                    a.fehler = format!("Ordner nicht angelegt: {e}");
                    a.neuer_ordner = Some(name);
                }
            }
        } else {
            a.neuer_ordner = Some(name);
        }
    }
    if a.dialog.filter.len() > 1 {
        let namen: Vec<String> = a.dialog.filter.iter().map(|(n, _)| n.clone()).collect();
        egui::ComboBox::from_label("Dateityp").selected_text(namen[a.filter.min(namen.len() - 1)].clone()).show_ui(ui, |ui| {
            for (i, n) in namen.iter().enumerate() {
                ui.selectable_value(&mut a.filter, i, n);
            }
        });
    }
    // Abschluss je nach Art
    match a.art {
        Art::Speichern => {
            ui.horizontal(|ui| {
                ui.label("Dateiname:");
                ui.add(egui::TextEdit::singleline(&mut a.name).desired_width(ui.available_width() - 120.0));
                if ui.add(egui::Button::new("💾 Speichern").min_size(egui::vec2(110.0, ZEILE))).clicked() && !a.name.trim().is_empty() {
                    let mut name = a.name.trim().to_string();
                    // Endung des Filters ergänzen, wenn keine angegeben ist
                    if Path::new(&name).extension().is_none()
                        && let Some(e) = a.dialog.filter.get(a.filter).and_then(|(_, e)| e.first()).filter(|e| *e != "*")
                    {
                        name = format!("{name}.{e}");
                    }
                    fertig = Some(Some(a.ordner.join(name)));
                }
            });
        }
        Art::Ordner => {
            if ui.add(egui::Button::new("✔ Diesen Ordner wählen").min_size(egui::vec2(0.0, ZEILE))).clicked() {
                fertig = Some(Some(a.ordner.clone()));
            }
        }
        Art::Oeffnen => {}
    }
    if !a.fehler.is_empty() {
        ui.colored_label(egui::Color32::RED, &a.fehler);
    }
    ui.separator();
    let (ordner, dateien) = eintraege(a);
    let mut wechsel = None;
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let breite = ui.available_width();
        for o in &ordner {
            let name = o.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let knopf = egui::Button::new(format!("🗀  {name}")).min_size(egui::vec2(breite, ZEILE)).right_text("");
            if ui.add(knopf).clicked() {
                wechsel = Some(o.clone());
            }
        }
        for d in &dateien {
            let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let groesse = std::fs::metadata(d).map(|m| m.len()).unwrap_or(0);
            let knopf = egui::Button::new(format!("🗋  {name}")).min_size(egui::vec2(breite, ZEILE)).right_text(groesse_text(groesse));
            if ui.add(knopf).clicked() {
                match a.art {
                    Art::Oeffnen => fertig = Some(Some(d.clone())),
                    Art::Speichern => a.name = name,
                    Art::Ordner => {}
                }
            }
        }
        if ordner.is_empty() && dateien.is_empty() {
            ui.label("(leer)");
        }
    });
    if let Some(o) = wechsel {
        a.ordner = o;
        a.fehler.clear();
    }
    fertig
}

fn groesse_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
