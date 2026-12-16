//! Vues de l'IHM, interchangeables sans relancer le client : Cockpit sombre, Cartes claires,
//! Matrice dense et Mini-fenêtre. Chaque vue a sa palette ; le panneau de détail, le journal et
//! les réglages restent communs (voir `ui.rs`).

use super::*;
use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Layout, Rect, RichText, Sense, Stroke, Vec2, vec2,
};
use std::collections::{HashMap, VecDeque};

/// Fichier (dossier de travail) où l'IHM retient la dernière vue choisie.
const FICHIER_VUE: &str = ".predict_vue";
/// Taille de la fenêtre en vue Mini.
pub const TAILLE_MINI: Vec2 = vec2(380.0, 680.0);
/// Taille par défaut des autres vues.
pub const TAILLE_NORMALE: Vec2 = vec2(1280.0, 820.0);
/// Prix retenus par paire pour les mini-courbes des cartes.
pub const POINTS_COURBE: usize = 60;

/// Vue de l'IHM.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Vue {
    Cockpit,
    Cartes,
    Matrice,
    Mini,
}

impl Vue {
    pub const TOUTES: [Vue; 4] = [Vue::Cockpit, Vue::Cartes, Vue::Matrice, Vue::Mini];

    pub fn libelle(self) -> &'static str {
        match self {
            Vue::Cockpit => "Cockpit",
            Vue::Cartes => "Cartes",
            Vue::Matrice => "Matrice",
            Vue::Mini => "Mini",
        }
    }

    /// Description affichée au survol du sélecteur de vue.
    pub fn aide(self) -> &'static str {
        match self {
            Vue::Cockpit => {
                "Cockpit sombre : une ligne par paire, détail de la paire choisie à droite."
            }
            Vue::Cartes => "Cartes claires : une carte aérée par paire avec sa mini-courbe.",
            Vue::Matrice => "Matrice dense : une colonne par indicateur, tout d'un coup d'œil.",
            Vue::Mini => "Mini-fenêtre : liste compacte, toujours au premier plan.",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Vue::Cockpit => "cockpit",
            Vue::Cartes => "cartes",
            Vue::Matrice => "matrice",
            Vue::Mini => "mini",
        }
    }

    /// Dernière vue retenue.
    ///
    /// Entrée : aucune (lit `.predict_vue` dans le dossier de travail).
    /// Sortie : vue enregistrée, Cockpit par défaut.
    pub fn charger() -> Self {
        let texte = std::fs::read_to_string(FICHIER_VUE).unwrap_or_default();
        Vue::TOUTES
            .into_iter()
            .find(|v| v.code() == texte.trim())
            .unwrap_or(Vue::Cockpit)
    }

    /// Retient la vue pour le prochain lancement ; un échec d'écriture est sans conséquence.
    pub fn enregistrer(self) {
        let _ = std::fs::write(FICHIER_VUE, self.code());
    }

    pub fn palette(self) -> Palette {
        match self {
            Vue::Cockpit => Palette::COCKPIT,
            Vue::Cartes => Palette::CARTES,
            Vue::Matrice => Palette::MATRICE,
            Vue::Mini => Palette::MINI,
        }
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Couleurs d'une vue.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub sombre: bool,
    /// Fond des panneaux.
    pub fond: Color32,
    /// Fond des cartes, lignes et champs.
    pub surface: Color32,
    /// Ligne choisie, boutons.
    pub surface_forte: Color32,
    pub bordure: Color32,
    pub texte: Color32,
    pub texte_doux: Color32,
    pub texte_faible: Color32,
    pub accent: Color32,
    pub hausse: Color32,
    pub baisse: Color32,
    pub calme: Color32,
    pub vigilance: Color32,
    pub generale: Color32,
    /// Fond d'un signal ou d'une case inactive.
    pub inactif: Color32,
}

impl Palette {
    pub const COCKPIT: Palette = Palette {
        sombre: true,
        fond: rgb(14, 17, 22),
        surface: rgb(20, 26, 34),
        surface_forte: rgb(30, 38, 49),
        bordure: rgb(32, 39, 50),
        texte: rgb(230, 232, 235),
        texte_doux: rgb(176, 184, 194),
        texte_faible: rgb(120, 131, 146),
        accent: rgb(90, 168, 255),
        hausse: rgb(90, 168, 255),
        baisse: rgb(255, 122, 122),
        calme: rgb(95, 212, 168),
        vigilance: rgb(245, 184, 61),
        generale: rgb(255, 138, 61),
        inactif: rgb(24, 30, 39),
    };

    pub const CARTES: Palette = Palette {
        sombre: false,
        fond: rgb(244, 245, 247),
        surface: rgb(255, 255, 255),
        surface_forte: rgb(234, 238, 244),
        bordure: rgb(223, 227, 233),
        texte: rgb(27, 31, 39),
        texte_doux: rgb(64, 72, 86),
        texte_faible: rgb(102, 111, 126),
        accent: rgb(35, 87, 217),
        hausse: rgb(31, 79, 196),
        baisse: rgb(180, 35, 24),
        calme: rgb(19, 120, 79),
        vigilance: rgb(150, 98, 0),
        generale: rgb(194, 65, 12),
        inactif: rgb(241, 243, 246),
    };

    pub const MATRICE: Palette = Palette {
        sombre: true,
        fond: rgb(19, 20, 22),
        surface: rgb(26, 27, 30),
        surface_forte: rgb(38, 40, 44),
        bordure: rgb(44, 46, 51),
        texte: rgb(216, 218, 222),
        texte_doux: rgb(169, 174, 182),
        texte_faible: rgb(118, 123, 132),
        accent: rgb(242, 181, 68),
        hausse: rgb(140, 190, 255),
        baisse: rgb(255, 150, 135),
        calme: rgb(143, 224, 181),
        vigilance: rgb(242, 200, 102),
        generale: rgb(255, 159, 90),
        inactif: rgb(26, 27, 30),
    };

    pub const MINI: Palette = Palette {
        sombre: true,
        fond: rgb(18, 23, 32),
        surface: rgb(24, 32, 43),
        surface_forte: rgb(31, 39, 50),
        bordure: rgb(35, 42, 53),
        texte: rgb(228, 232, 238),
        texte_doux: rgb(178, 186, 197),
        texte_faible: rgb(122, 132, 148),
        accent: rgb(125, 178, 255),
        hausse: rgb(125, 178, 255),
        baisse: rgb(255, 128, 128),
        calme: rgb(76, 199, 154),
        vigilance: rgb(245, 184, 61),
        generale: rgb(255, 138, 61),
        inactif: rgb(24, 32, 43),
    };

    /// Couleur d'un sens d'alerte (gris sans sens).
    pub fn direction(&self, direction: Option<DirectionAlerte>) -> Color32 {
        match direction {
            Some(DirectionAlerte::Hausse) => self.hausse,
            Some(DirectionAlerte::Baisse) => self.baisse,
            None => self.texte_faible,
        }
    }

    /// Couleur d'un niveau d'alerte.
    pub fn niveau(&self, niveau: NiveauAlerte, direction: Option<DirectionAlerte>) -> Color32 {
        match niveau {
            NiveauAlerte::Calme => self.calme,
            NiveauAlerte::Observation => self.texte_doux,
            NiveauAlerte::VigilanceGenerale => self.generale,
            NiveauAlerte::Vigilance if direction == Some(DirectionAlerte::Baisse) => self.vigilance,
            NiveauAlerte::Vigilance | NiveauAlerte::Confirme => self.direction(direction),
        }
    }

    /// Couleur d'une tendance de fond.
    pub fn tendance(&self, tendance: Tendance) -> Color32 {
        match tendance {
            Tendance::Haussiere => self.hausse,
            Tendance::Baissiere => self.baisse,
            Tendance::Neutre => self.texte_faible,
        }
    }

    /// Fond teinté d'une couleur (pastille, case de la matrice).
    pub fn teinte(&self, couleur: Color32) -> Color32 {
        couleur.gamma_multiply(if self.sombre { 0.22 } else { 0.14 })
    }

    /// Applique la palette, les tailles de texte et l'espacement à l'interface.
    ///
    /// Entrée : contexte egui.
    /// Sortie : aucune ; vaut pour les thèmes clair et sombre du système.
    pub fn appliquer(&self, ctx: &egui::Context) {
        let mut v = if self.sombre {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.panel_fill = self.fond;
        v.window_fill = self.surface;
        v.window_stroke = Stroke::new(1.0, self.bordure);
        v.faint_bg_color = self.surface;
        v.extreme_bg_color = if self.sombre {
            self.fond.gamma_multiply(0.8)
        } else {
            Color32::WHITE
        };
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = self.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, self.texte);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.bordure);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.texte);
        v.widgets.inactive.weak_bg_fill = self.surface_forte;
        v.widgets.inactive.bg_fill = self.surface_forte;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, self.texte);
        v.widgets.hovered.weak_bg_fill = self.bordure;
        v.widgets.hovered.bg_fill = self.bordure;
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = 6.into();
        }
        v.window_corner_radius = 10.into();
        ctx.set_visuals_of(egui::Theme::Dark, v.clone());
        ctx.set_visuals_of(egui::Theme::Light, v);
        ctx.all_styles_mut(|s| {
            use egui::TextStyle;
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(14.0));
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(13.5));
            s.text_styles
                .insert(TextStyle::Small, FontId::proportional(11.5));
            s.text_styles
                .insert(TextStyle::Heading, FontId::proportional(19.0));
            s.text_styles
                .insert(TextStyle::Monospace, FontId::monospace(13.0));
            s.spacing.item_spacing = vec2(8.0, 6.0);
            s.spacing.button_padding = vec2(10.0, 4.0);
            // Les libellés ne capturent pas le clic : une ligne ou une carte entière reste cliquable.
            s.interaction.selectable_labels = false;
        });
    }
}

/// Ce dont une vue a besoin pour se dessiner.
pub struct DonneesVue<'a> {
    pub palette: &'a Palette,
    pub paires: &'a BTreeMap<String, SignalVisuel>,
    pub parametrages: &'a Parametrages,
    /// Paire dont le détail est ouvert.
    pub choisie: Option<&'a str>,
    pub historique: &'a HashMap<String, VecDeque<f64>>,
}

/// Demande d'une vue à l'application.
pub enum ActionVue {
    /// Ouvre le détail d'une paire.
    Choisir(String),
    /// Quitte la vue Mini (vers la vue précédente), en ouvrant éventuellement une paire.
    Agrandir(Option<String>),
}

const FAMILLES: [TypePaire; 3] = [
    TypePaire::Exposition,
    TypePaire::Rotation,
    TypePaire::Refuge,
];

/// Question à laquelle répond une famille.
fn question(famille: TypePaire) -> &'static str {
    match famille {
        TypePaire::Exposition => "Le marché baisse-t-il en euros ?",
        TypePaire::Rotation => "L'altcoin fait-il mieux que le BTC ?",
        TypePaire::Refuge => "L'or prend-il le dessus sur le BTC ?",
    }
}

/// Paires regroupées par famille, familles vides omises.
fn par_famille(paires: &BTreeMap<String, SignalVisuel>) -> Vec<(TypePaire, Vec<&SignalVisuel>)> {
    FAMILLES
        .into_iter()
        .map(|f| {
            (
                f,
                paires
                    .values()
                    .filter(|s| s.type_paire == f)
                    .collect::<Vec<_>>(),
            )
        })
        .filter(|(_, membres)| !membres.is_empty())
        .collect()
}

/// Sens d'un signal précoce s'il est actif.
fn actif(signal: &SignalVisuel, type_signal: SignalPrecoce) -> Option<DirectionAlerte> {
    signal
        .signaux_detection
        .iter()
        .find(|s| s.signal == type_signal)
        .map(|s| s.direction)
}

/// Lettre d'un signal précoce dans les vues compactes.
fn lettre(type_signal: SignalPrecoce) -> &'static str {
    match type_signal {
        SignalPrecoce::Structure => "S",
        SignalPrecoce::EcartExtreme => "E",
        SignalPrecoce::Divergence => "D",
        SignalPrecoce::CroisementDi => "X",
    }
}

/// Description d'un signal précoce et de son état pour une paire.
fn aide_etat_signal(
    signal: &SignalVisuel,
    type_signal: SignalPrecoce,
    d: &ConfigurationDetection,
) -> String {
    let etat = match actif(signal, type_signal) {
        Some(sens) => format!("Actif : {} {}.", fleche(sens), sens.libelle()),
        None => "Inactif.".to_string(),
    };
    format!("{}\n\n{etat}", aide_signal(type_signal, d))
}

/// Description d'une paire au survol (vues compactes).
fn resume_paire(signal: &SignalVisuel) -> String {
    let signaux: Vec<String> = signal
        .signaux_detection
        .iter()
        .map(|s| format!("{} {}", fleche(s.direction), s.signal.libelle()))
        .collect();
    format!(
        "{} — {}\nPrix : {} ({})\nSignaux précoces : {}\nRSI : {} · ADX : {:.1} · score {}/100",
        formater_paire(&signal.symbole),
        texte_niveau(signal),
        formater_prix(signal.prix),
        signal.unite,
        if signaux.is_empty() {
            "aucun".to_string()
        } else {
            signaux.join(", ")
        },
        signal.rsi.map_or("—".to_string(), |r| format!("{r:.1}")),
        signal.adx,
        signal.score
    )
}

/// Couleur du prix selon la dernière variation.
fn couleur_prix(p: &Palette, signal: &SignalVisuel) -> Color32 {
    if signal.prix > signal.prix_precedent {
        p.calme
    } else if signal.prix < signal.prix_precedent {
        p.baisse
    } else {
        p.texte_doux
    }
}

/// Point de couleur (état, niveau), dessiné : le caractère ● manque dans les polices d'egui.
pub fn point(ui: &mut egui::Ui, couleur: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, couleur);
}

/// Pastille arrondie teintée.
///
/// Entrées : interface, palette, texte, couleur et description au survol.
/// Sortie : réponse de la pastille.
pub fn pastille(
    ui: &mut egui::Ui,
    p: &Palette,
    texte: &str,
    couleur: Color32,
    aide: &str,
) -> egui::Response {
    egui::Frame::new()
        .fill(p.teinte(couleur))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(texte).size(12.0).strong().color(couleur));
        })
        .response
        .on_hover_text(aide)
}

/// Carré coloré d'un signal précoce (S, E, D, X).
fn carre_signal(
    ui: &mut egui::Ui,
    p: &Palette,
    signal: &SignalVisuel,
    type_signal: SignalPrecoce,
    d: &ConfigurationDetection,
) {
    let (rect, reponse) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
    let sens = actif(signal, type_signal);
    let (fond, texte) = match sens {
        Some(s) => (p.teinte(p.direction(Some(s))), p.direction(Some(s))),
        None => (p.inactif, p.texte_faible.gamma_multiply(0.6)),
    };
    ui.painter().rect_filled(rect, 5.0, fond);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        lettre(type_signal),
        FontId::proportional(11.0),
        texte,
    );
    reponse.on_hover_text(aide_etat_signal(signal, type_signal, d));
}

/// Mini-courbe des derniers prix reçus.
fn courbe(ui: &mut egui::Ui, points: Option<&VecDeque<f64>>, couleur: Color32, taille: Vec2) {
    let (rect, reponse) = ui.allocate_exact_size(taille, Sense::hover());
    let Some(points) = points.filter(|p| p.len() >= 2) else {
        return;
    };
    let (min, max) = points
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let etendue = (max - min).max(f64::EPSILON);
    let n = (points.len() - 1) as f32;
    let ligne: Vec<egui::Pos2> = points
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            egui::pos2(
                rect.left() + rect.width() * i as f32 / n,
                rect.bottom() - 2.0 - (rect.height() - 4.0) * ((x - min) / etendue) as f32,
            )
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(ligne, Stroke::new(1.8, couleur)));
    reponse.on_hover_text("Évolution des derniers prix reçus depuis l'ouverture de l'IHM.");
}

/// Cellule de largeur fixe, alignée à gauche ou à droite.
fn cellule<R>(
    ui: &mut egui::Ui,
    largeur: f32,
    droite: bool,
    contenu: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let layout = if droite {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    ui.allocate_ui_with_layout(vec2(largeur, 26.0), layout, contenu)
        .inner
}

/// Titre d'une famille avec sa question.
fn titre_famille(ui: &mut egui::Ui, p: &Palette, famille: TypePaire, grand: bool) {
    ui.horizontal(|ui| {
        let titre = RichText::new(famille.libelle()).strong();
        let titre = if grand {
            titre.size(16.0).color(p.texte)
        } else {
            titre.size(12.0).color(p.texte_faible)
        };
        ui.label(titre).on_hover_text(aide_famille(famille));
        ui.label(
            RichText::new(question(famille))
                .size(12.0)
                .color(p.texte_faible),
        )
        .on_hover_text(aide_famille(famille));
    });
}

/// Zone cliquable posée sur un rectangle déjà dessiné.
fn clic(ui: &mut egui::Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> bool {
    ui.interact(rect, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

// ---------------------------------------------------------------------------
// A · Cockpit sombre
// ---------------------------------------------------------------------------

/// Liste des paires par famille : prix, signaux précoces, niveau, RSI, ADX.
///
/// Entrées : interface et données de la vue.
/// Sortie : paire cliquée, s'il y en a une.
pub fn cockpit(ui: &mut egui::Ui, d: &DonneesVue) -> Option<ActionVue> {
    let p = d.palette;
    let mut action = None;
    let colonnes: [(&str, f32, bool, &str); 6] = [
        (
            "Paire",
            130.0,
            false,
            "Paire surveillée. Cliquez une ligne pour ouvrir son détail à droite.",
        ),
        (
            "Prix",
            110.0,
            true,
            "Dernier prix reçu (vert : en hausse, rouge : en baisse depuis la bougie précédente).",
        ),
        ("Signaux précoces", 130.0, false, AIDE_SIGNAUX_PRECOCES),
        ("Niveau", 210.0, false, AIDE_NIVEAUX),
        ("RSI", 50.0, true, AIDE_RSI),
        ("ADX", 50.0, true, AIDE_ADX),
    ];
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (famille, membres) in par_famille(d.paires) {
            ui.add_space(10.0);
            titre_famille(ui, p, famille, false);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                for (nom, largeur, droite, aide) in colonnes {
                    cellule(ui, largeur, droite, |ui| {
                        ui.label(RichText::new(nom).size(11.0).color(p.texte_faible))
                            .on_hover_text(aide);
                    });
                }
            });
            for signal in membres {
                let strat = d.parametrages.resoudre(&signal.symbole);
                let choisie = d.choisie == Some(signal.symbole.as_str());
                let cadre = egui::Frame::new()
                    .fill(if choisie { p.surface_forte } else { p.surface })
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(12, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            cellule(ui, colonnes[0].1, false, |ui| {
                                ui.label(RichText::new(formater_paire(&signal.symbole)).strong().color(p.texte));
                                if signal.synthetique {
                                    ui.label(RichText::new("calculée").size(10.5).color(p.texte_faible))
                                        .on_hover_text("Paire calculée dans le moteur (quotient de deux paires en euros).");
                                }
                            });
                            cellule(ui, colonnes[1].1, true, |ui| {
                                ui.label(RichText::new(formater_prix(signal.prix)).monospace().color(couleur_prix(p, signal)));
                            });
                            cellule(ui, colonnes[2].1, false, |ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                for t in SignalPrecoce::TOUS {
                                    carre_signal(ui, p, signal, t, &strat.detection);
                                }
                            });
                            cellule(ui, colonnes[3].1, false, |ui| {
                                pastille(ui, p, &texte_niveau(signal), p.niveau(signal.niveau, signal.direction_alerte), AIDE_NIVEAUX);
                            });
                            cellule(ui, colonnes[4].1, true, |ui| {
                                ui.label(RichText::new(signal.rsi.map_or("—".into(), |r| format!("{r:.1}"))).monospace().color(p.texte_doux))
                                    .on_hover_text(AIDE_RSI);
                            });
                            cellule(ui, colonnes[5].1, true, |ui| {
                                let couleur = if signal.adx_valide { p.calme } else { p.texte_doux };
                                ui.label(RichText::new(format!("{:.1}", signal.adx)).monospace().color(couleur))
                                    .on_hover_text(AIDE_ADX);
                            });
                        });
                    });
                if clic(ui, cadre.response.rect, ("cockpit", &signal.symbole)) {
                    action = Some(ActionVue::Choisir(signal.symbole.clone()));
                }
                ui.add_space(2.0);
            }
        }
    });
    action
}

// ---------------------------------------------------------------------------
// B · Cartes claires
// ---------------------------------------------------------------------------

/// Cartes par famille : niveau, prix, mini-courbe, signaux précoces et quatre mesures.
///
/// Entrées : interface et données de la vue.
/// Sortie : carte cliquée, s'il y en a une.
pub fn cartes(ui: &mut egui::Ui, d: &DonneesVue) -> Option<ActionVue> {
    let p = d.palette;
    let mut action = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (famille, membres) in par_famille(d.paires) {
                ui.add_space(12.0);
                titre_famille(ui, p, famille, true);
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
                    for signal in membres {
                        let strat = d.parametrages.resoudre(&signal.symbole);
                        let choisie = d.choisie == Some(signal.symbole.as_str());
                        let cadre = egui::Frame::new()
                            .fill(p.surface)
                            .stroke(Stroke::new(
                                if choisie { 2.0 } else { 1.0 },
                                if choisie { p.accent } else { p.bordure },
                            ))
                            .corner_radius(14.0)
                            .inner_margin(egui::Margin::same(14))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(250.0);
                                    ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(formater_paire(&signal.symbole))
                                                .strong()
                                                .size(15.0)
                                                .color(p.texte),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                pastille(
                                                    ui,
                                                    p,
                                                    &signal.niveau.libelle(signal.direction_alerte),
                                                    p.niveau(
                                                        signal.niveau,
                                                        signal.direction_alerte,
                                                    ),
                                                    AIDE_NIVEAUX,
                                                );
                                            },
                                        );
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(formater_prix(signal.prix))
                                                .monospace()
                                                .size(20.0)
                                                .color(p.texte),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                courbe(
                                                    ui,
                                                    d.historique.get(&signal.symbole),
                                                    couleur_prix(p, signal),
                                                    vec2(90.0, 30.0),
                                                );
                                            },
                                        );
                                    });
                                    egui::Grid::new(("signaux_carte", &signal.symbole))
                                        .num_columns(2)
                                        .spacing([5.0, 5.0])
                                        .show(ui, |ui| {
                                            for (i, t) in
                                                SignalPrecoce::TOUS.into_iter().enumerate()
                                            {
                                                let sens = actif(signal, t);
                                                let texte = match sens {
                                                    Some(s) => {
                                                        format!("{} {}", fleche(s), t.libelle())
                                                    }
                                                    None => t.libelle().to_string(),
                                                };
                                                let couleur = match sens {
                                                    Some(s) => p.direction(Some(s)),
                                                    None => p.texte_faible,
                                                };
                                                egui::Frame::new()
                                                    .fill(if sens.is_some() {
                                                        p.teinte(couleur)
                                                    } else {
                                                        p.inactif
                                                    })
                                                    .corner_radius(6.0)
                                                    .inner_margin(egui::Margin::symmetric(7, 2))
                                                    .show(ui, |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(texte)
                                                                    .size(11.0)
                                                                    .color(couleur),
                                                            )
                                                            .extend(),
                                                        );
                                                    })
                                                    .response
                                                    .on_hover_text(aide_etat_signal(
                                                        signal,
                                                        t,
                                                        &strat.detection,
                                                    ));
                                                if i % 2 == 1 {
                                                    ui.end_row();
                                                }
                                            }
                                        });
                                    ui.separator();
                                    ui.columns(4, |colonnes| {
                                        let volume = if signal.synthetique {
                                            "n/a".to_string()
                                        } else {
                                            format!("{:.2}×", signal.ratio_volume)
                                        };
                                        let mesures = [
                                            (
                                                "TENDANCE",
                                                match signal.tendance {
                                                    Tendance::Haussiere => "Hausse",
                                                    Tendance::Baissiere => "Baisse",
                                                    Tendance::Neutre => "Neutre",
                                                }
                                                .to_string(),
                                                p.tendance(signal.tendance),
                                                AIDE_EMA,
                                            ),
                                            (
                                                "ADX",
                                                format!("{:.1}", signal.adx),
                                                if signal.adx_valide {
                                                    p.calme
                                                } else {
                                                    p.texte_doux
                                                },
                                                AIDE_ADX,
                                            ),
                                            (
                                                "VOLUME",
                                                volume,
                                                if signal.volume_valide {
                                                    p.calme
                                                } else {
                                                    p.texte_doux
                                                },
                                                AIDE_VOLUME,
                                            ),
                                            (
                                                "RSI",
                                                signal
                                                    .rsi
                                                    .map_or("—".into(), |r| format!("{r:.1}")),
                                                p.texte_doux,
                                                AIDE_RSI,
                                            ),
                                        ];
                                        for (ui, (nom, valeur, couleur, aide)) in
                                            colonnes.iter_mut().zip(mesures)
                                        {
                                            ui.label(
                                                RichText::new(nom).size(10.0).color(p.texte_faible),
                                            )
                                            .on_hover_text(aide);
                                            ui.label(
                                                RichText::new(valeur)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(couleur),
                                            )
                                            .on_hover_text(aide);
                                        }
                                    });
                                });
                            });
                        if clic(ui, cadre.response.rect, ("carte", &signal.symbole)) {
                            action = Some(ActionVue::Choisir(signal.symbole.clone()));
                        }
                    }
                });
            }
        });
    action
}

// ---------------------------------------------------------------------------
// C · Matrice dense
// ---------------------------------------------------------------------------

/// Case colorée de la matrice.
fn case(ui: &mut egui::Ui, fond: Color32, texte: Color32, valeur: &str, largeur: f32, aide: &str) {
    egui::Frame::new()
        .fill(fond)
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(6, 5))
        .show(ui, |ui| {
            ui.set_min_width(largeur);
            ui.vertical_centered(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(valeur).monospace().size(12.0).color(texte))
                        .extend(),
                );
            });
        })
        .response
        .on_hover_text(aide);
}

/// Tableau : une ligne par paire, une colonne par indicateur, cases colorées par sens.
///
/// Entrées : interface et données de la vue.
/// Sortie : paire cliquée, s'il y en a une.
pub fn matrice(ui: &mut egui::Ui, d: &DonneesVue) -> Option<ActionVue> {
    let p = d.palette;
    let mut action = None;
    let colonnes: [(&str, &str); 12] = [
        (
            "PAIRE",
            "Paires regroupées par famille. Cliquez une paire pour ouvrir son détail.",
        ),
        ("NIVEAU", AIDE_NIVEAUX),
        ("TENDANCE", AIDE_EMA),
        ("ADX", AIDE_ADX),
        (
            "DI+ / DI−",
            "Lignes directionnelles positive et négative : la plus haute donne le sens dominant.",
        ),
        ("VOLUME", AIDE_VOLUME),
        ("RSI", AIDE_RSI),
        (
            "STRUCT.",
            "Cassure de structure : clôture au-delà du dernier plus haut ou plus bas local.",
        ),
        (
            "ÉCART",
            "Écart extrême : clôture à plus de k × ATR de l'extrême des N dernières bougies.",
        ),
        (
            "DIVERG.",
            "Divergence RSI : le prix fait un nouveau sommet (ou creux), le RSI non.",
        ),
        ("CROIS. DI", "Croisement récent de DI+ et DI−."),
        ("SCORE", AIDE_SCORE),
    ];
    let inactif = (p.inactif, p.texte_faible.gamma_multiply(0.7));
    let sens = |s: Option<DirectionAlerte>| match s {
        Some(s) => (p.teinte(p.direction(Some(s))), p.direction(Some(s))),
        None => inactif,
    };
    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("matrice")
                .spacing([3.0, 3.0])
                .show(ui, |ui| {
                    for (nom, aide) in colonnes {
                        ui.label(RichText::new(nom).size(10.5).color(p.texte_faible))
                            .on_hover_text(aide);
                    }
                    ui.end_row();
                    for (famille, membres) in par_famille(d.paires) {
                        for signal in membres {
                            let strat = d.parametrages.resoudre(&signal.symbole);
                            let choisie = d.choisie == Some(signal.symbole.as_str());
                            let nom = egui::Frame::new()
                                .fill(if choisie { p.surface_forte } else { p.surface })
                                .corner_radius(4.0)
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.set_min_width(130.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(formater_paire(&signal.symbole))
                                                .strong()
                                                .size(12.5)
                                                .color(p.texte),
                                        );
                                        ui.label(
                                            RichText::new(match famille {
                                                TypePaire::Exposition => "expo",
                                                TypePaire::Rotation => "rot.",
                                                TypePaire::Refuge => "refuge",
                                            })
                                            .size(10.5)
                                            .color(p.texte_faible),
                                        );
                                    });
                                });
                            if clic(ui, nom.response.rect, ("matrice", &signal.symbole)) {
                                action = Some(ActionVue::Choisir(signal.symbole.clone()));
                            }
                            let niveau = p.niveau(signal.niveau, signal.direction_alerte);
                            let niveau_court = match signal.direction_alerte {
                                Some(s) if signal.niveau != NiveauAlerte::Calme => {
                                    format!("{} {}", signal.niveau.libelle(Some(s)), fleche(s))
                                }
                                _ => signal.niveau.libelle(signal.direction_alerte),
                            };
                            case(
                                ui,
                                p.teinte(niveau),
                                niveau,
                                &niveau_court,
                                170.0,
                                AIDE_NIVEAUX,
                            );
                            let (f, t) = sens(DirectionAlerte::depuis_tendance(signal.tendance));
                            case(ui, f, t, signal.tendance.libelle(), 70.0, AIDE_EMA);
                            let (f, t) = if signal.adx_valide {
                                (p.teinte(p.calme), p.calme)
                            } else {
                                inactif
                            };
                            case(ui, f, t, &format!("{:.1}", signal.adx), 44.0, AIDE_ADX);
                            let (di, dominant) = match (signal.di_plus, signal.di_moins) {
                                (Some(a), Some(b)) => (
                                    format!("{a:.0} / {b:.0}"),
                                    Some(if a >= b {
                                        DirectionAlerte::Hausse
                                    } else {
                                        DirectionAlerte::Baisse
                                    }),
                                ),
                                _ => ("—".to_string(), None),
                            };
                            let (f, t) = sens(dominant);
                            case(
                                ui,
                                f,
                                t,
                                &di,
                                64.0,
                                "DI+ / DI− : la plus haute donne le sens dominant.",
                            );
                            let (f, t) = if signal.volume_valide {
                                (p.teinte(p.calme), p.calme)
                            } else {
                                inactif
                            };
                            let volume = if signal.synthetique {
                                "n/a".to_string()
                            } else {
                                format!("{:.2}×", signal.ratio_volume)
                            };
                            case(ui, f, t, &volume, 52.0, AIDE_VOLUME);
                            let (f, t) = match signal.rsi {
                                Some(r) if r >= 70.0 => sens(Some(DirectionAlerte::Baisse)),
                                Some(r) if r <= 30.0 => sens(Some(DirectionAlerte::Hausse)),
                                _ => inactif,
                            };
                            case(
                                ui,
                                f,
                                t,
                                &signal.rsi.map_or("—".into(), |r| format!("{r:.1}")),
                                44.0,
                                AIDE_RSI,
                            );
                            for t_signal in SignalPrecoce::TOUS {
                                let s = actif(signal, t_signal);
                                let (f, t) = sens(s);
                                let texte = s.map_or("·", fleche);
                                case(
                                    ui,
                                    f,
                                    t,
                                    texte,
                                    40.0,
                                    &aide_etat_signal(signal, t_signal, &strat.detection),
                                );
                            }
                            let (f, t) = if signal.score >= strat.score_min_alerte.min(100) as u8 {
                                (p.teinte(p.calme), p.calme)
                            } else if signal.score >= 50 {
                                (p.teinte(p.vigilance), p.vigilance)
                            } else {
                                inactif
                            };
                            case(ui, f, t, &signal.score.to_string(), 40.0, AIDE_SCORE);
                            ui.end_row();
                        }
                    }
                });
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                for (couleur, texte) in [
                    (p.teinte(p.baisse), "à la baisse"),
                    (p.teinte(p.hausse), "à la hausse"),
                    (p.teinte(p.calme), "critère validé"),
                    (p.inactif, "inactif"),
                ] {
                    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    ui.painter().rect_filled(rect, 3.0, couleur);
                    ui.label(RichText::new(texte).size(11.0).color(p.texte_faible));
                    ui.add_space(8.0);
                }
                ui.label(
                    RichText::new("Survolez un en-tête ou une case pour sa description.")
                        .size(11.0)
                        .color(p.texte_faible),
                );
            });
        });
    action
}

// ---------------------------------------------------------------------------
// E · Mini-fenêtre
// ---------------------------------------------------------------------------

/// Phrase résumant l'état du marché.
fn etat_marche(paires: &BTreeMap<String, SignalVisuel>) -> (String, String) {
    if let Some(sens) = paires.values().find_map(|s| s.vigilance_generale) {
        return (
            format!("Vigilance générale : {}", sens.libelle()),
            "Plusieurs paires basculent ensemble.".to_string(),
        );
    }
    let compter = |niveaux: &[NiveauAlerte], sens: Option<DirectionAlerte>| {
        paires
            .values()
            .filter(|s| {
                niveaux.contains(&s.niveau) && (sens.is_none() || s.direction_alerte == sens)
            })
            .count()
    };
    let baisse = Some(DirectionAlerte::Baisse);
    let obs = compter(&[NiveauAlerte::Observation], None);
    let vigilances = compter(&[NiveauAlerte::Vigilance], baisse);
    let retournements = compter(&[NiveauAlerte::Confirme], baisse);
    let reprises = compter(
        &[NiveauAlerte::Vigilance, NiveauAlerte::Confirme],
        Some(DirectionAlerte::Hausse),
    );
    let titre = if retournements > 0 {
        "Retournement baissier en cours"
    } else if vigilances > 0 {
        "Vigilance à la baisse"
    } else if obs > 0 {
        "Calme, à surveiller"
    } else {
        "Marché calme"
    };
    (
        titre.to_string(),
        format!("{obs} observation(s) · {vigilances} vigilance(s) · {reprises} reprise(s)"),
    )
}

/// Libellé court d'une paire : « BTC » pour une paire en euros, « ETH/BTC » sinon.
fn nom_court(signal: &SignalVisuel) -> String {
    match signal.symbole.strip_suffix("EUR") {
        Some(base) if signal.type_paire == TypePaire::Exposition => base.to_string(),
        _ => formater_paire(&signal.symbole).replace(" / ", "/"),
    }
}

/// Liste compacte des paires, pour une petite fenêtre toujours visible.
///
/// Entrées : interface, données de la vue et vrai si le flux est vivant.
/// Sortie : demande d'agrandissement, s'il y en a une.
pub fn mini(ui: &mut egui::Ui, d: &DonneesVue, en_direct: bool) -> Option<ActionVue> {
    let p = d.palette;
    let mut action = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Predict").strong().size(15.0).color(p.texte));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .small_button("Agrandir")
                .on_hover_text("Revenir à la grande fenêtre, dans la vue précédente")
                .clicked()
            {
                action = Some(ActionVue::Agrandir(None));
            }
            let unite = d.paires.values().next().map_or("", |s| s.unite.as_str());
            ui.label(
                RichText::new(format!(
                    "{} · {unite}",
                    if en_direct { "en direct" } else { "en attente" }
                ))
                .size(12.0)
                .color(p.texte_faible),
            );
            point(ui, if en_direct { p.calme } else { p.texte_faible });
        });
    });
    let (titre, detail) = etat_marche(d.paires);
    egui::Frame::new()
        .fill(p.surface)
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(titre).strong().color(p.texte));
            ui.label(RichText::new(detail).size(12.0).color(p.texte_doux));
        })
        .response
        .on_hover_text(AIDE_NIVEAUX);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (famille, membres) in par_famille(d.paires) {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(famille.libelle().to_uppercase())
                        .size(10.5)
                        .strong()
                        .color(p.texte_faible),
                )
                .on_hover_text(aide_famille(famille));
                for signal in membres {
                    let couleur = p.niveau(signal.niveau, signal.direction_alerte);
                    let ligne = egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(6, 3))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                point(ui, couleur);
                                cellule(ui, 78.0, false, |ui| {
                                    ui.label(
                                        RichText::new(nom_court(signal)).strong().color(p.texte),
                                    );
                                });
                                cellule(ui, 110.0, true, |ui| {
                                    ui.label(
                                        RichText::new(formater_prix(signal.prix))
                                            .monospace()
                                            .size(12.0)
                                            .color(couleur_prix(p, signal)),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let hausse =
                                        signal.direction_alerte == Some(DirectionAlerte::Hausse);
                                    let niveau = match signal.niveau {
                                        NiveauAlerte::Calme => "Calme",
                                        NiveauAlerte::Observation => "Observation",
                                        NiveauAlerte::Vigilance if hausse => "Reprise poss.",
                                        NiveauAlerte::Vigilance => "Vigilance",
                                        NiveauAlerte::VigilanceGenerale => "Vig. générale",
                                        NiveauAlerte::Confirme if hausse => "Reprise",
                                        NiveauAlerte::Confirme => "Retournement",
                                    };
                                    let niveau = match signal.direction_alerte {
                                        Some(s) if signal.niveau != NiveauAlerte::Calme => {
                                            format!("{niveau} {}", fleche(s))
                                        }
                                        _ => niveau.to_string(),
                                    };
                                    ui.label(RichText::new(niveau).size(12.0).color(couleur));
                                });
                            });
                        });
                    let reponse = ui
                        .interact(
                            ligne.response.rect,
                            ui.id().with(("mini", &signal.symbole)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(resume_paire(signal));
                    if reponse.clicked() {
                        action = Some(ActionVue::Agrandir(Some(signal.symbole.clone())));
                    }
                }
            }
        });
    action
}
