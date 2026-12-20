mod filtre;
mod vues;

use crate::client::{ClientMoteur, RetourReseau};
use crate::config::{
    ChoixNotifications, ConfigurationDetection, ConfigurationStrategie, ModeAdx,
    NOMBRE_SIGNAUX_PRECOCES, Parametrages, Portee,
};
use crate::core::detection::{SignalDetection, SignalPrecoce};
use crate::core::modeles::{DirectionAlerte, Tendance, TypePaire};
use crate::core::niveaux::NiveauAlerte;
use crate::data::sources::Fournisseur;
use crate::protocole::{
    ContenuDossier, ContenuEvenement, EtatMoteur, ReponseMoteur, RequeteIhm, RessourcesServeur,
};
use crate::serveurs::{ServeursConnus, normaliser_adresse};
use chrono::{Datelike, Duration, NaiveDate};
use filtre::{CategorieAlerte, FiltreAlertes};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use vues::{ActionVue, DonneesVue, Palette, Vue};

/// Alertes conservées dans le journal affiché.
const JOURNAL_ALERTES_MAX: usize = 5000;

#[derive(Debug, PartialEq, Clone, Copy, Serialize, Deserialize)]
pub enum ModeExecution {
    TempsReel,
    Simulation,
    BacktestPeriode,
    BacktestFichier,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum NotificationMoteur {
    Statut(String),
    /// Message ponctuel (ex. sauvegarde) qui ne remplace pas le statut du mode en cours.
    Info(String),
    Erreur(String),
    Echec(String),
}

/// Ordre envoyé par l'IHM au moteur Tokio.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CommandeMoteur {
    Arreter {
        generation: u64,
        mode: ModeExecution,
    },
    SauvegarderParametrages {
        parametrages: Parametrages,
    },
    Demarrer {
        generation: u64,
        mode: ModeExecution,
        date_debut: String,
        date_fin: String,
        chemin_fichier: String,
        symboles_test: Vec<String>,
        parametrages: Parametrages,
        fournisseurs: Vec<Fournisseur>,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SignalVisuel {
    /// Numéro de session : les signaux d'un ancien mode sont ignorés par l'IHM.
    pub generation: u64,
    pub symbole: String,
    pub prix: f64,
    /// Clôture de la bougie précédente, référence de la couleur du prix.
    pub prix_precedent: f64,
    pub score: u8,
    pub adx: f64,
    pub adx_valide: bool,
    pub ratio_volume: f64,
    pub volume_valide: bool,
    pub tendance: Tendance,
    pub est_alerte: bool,
    pub unite: String,
    pub horodatage: String,
    /// Niveau d'alerte affiché (vigilance générale comprise) et son sens.
    #[serde(default)]
    pub niveau: NiveauAlerte,
    #[serde(default)]
    pub direction_alerte: Option<DirectionAlerte>,
    /// Dernier sens confirmé (EMA, Supertrend, ADX, volume).
    #[serde(default)]
    pub tendance_confirmee: Option<DirectionAlerte>,
    /// Vigilance générale en cours sur le marché.
    #[serde(default)]
    pub vigilance_generale: Option<DirectionAlerte>,
    #[serde(default)]
    pub rsi: Option<f64>,
    #[serde(default)]
    pub di_plus: Option<f64>,
    #[serde(default)]
    pub di_moins: Option<f64>,
    #[serde(default)]
    pub adx_en_hausse: bool,
    #[serde(default)]
    pub type_paire: TypePaire,
    /// Paire calculée dans le moteur (pas de volume).
    #[serde(default)]
    pub synthetique: bool,
    /// Plateformes qui fournissent la paire en temps réel.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Signaux de détection précoce actifs.
    #[serde(default)]
    pub signaux_detection: Vec<SignalDetection>,
    /// Vrai si la bougie clôturée fait apparaître un niveau notifiable (vigilance, confirmation).
    #[serde(default)]
    pub nouvelle_alerte: bool,
}

/// Intervalles de bougies acceptés par Binance.
const UNITES_TEMPS: &[&str] = &[
    "1m", "3m", "5m", "15m", "30m", "1h", "2h", "4h", "6h", "8h", "12h", "1d",
];

/// Prix avec les milliers séparés par une espace (ex. `12 345.67`).
///
/// Entrée : prix numérique.
/// Sortie : prix formaté avec deux décimales à partir de 10, et assez de décimales en dessous
/// pour garder environ cinq chiffres significatifs (ex. `0.031199`, `0.000016800`).
fn formater_prix(prix: f64) -> String {
    let decimales = if prix.abs() >= 10.0 || prix == 0.0 {
        2
    } else {
        (4 - prix.abs().log10().floor() as i32).clamp(2, 10) as usize
    };
    let texte = format!("{prix:.decimales$}");
    let (signe, reste) = texte
        .strip_prefix('-')
        .map_or(("", texte.as_str()), |r| ("-", r));
    let (entier, decimales) = reste.split_once('.').unwrap_or((reste, ""));
    let mut groupes = String::new();
    for (i, c) in entier.chars().enumerate() {
        if i > 0 && (entier.len() - i) % 3 == 0 {
            groupes.push(' ');
        }
        groupes.push(c);
    }
    format!("{signe}{groupes}.{decimales}")
}

/// Ajoute un séparateur lisible entre une paire et sa devise de cotation connue.
///
/// Entrée : symbole sans séparateur.
/// Sortie : paire formatée, ou symbole inchangé si aucune devise fiat ne correspond.
fn formater_paire(symbole: &str) -> String {
    const DEVISES_FIAT: &[&str] = &[
        "AED", "ARS", "AUD", "BRL", "CAD", "CHF", "CLP", "CNY", "CZK", "DKK", "EUR", "GBP", "HKD",
        "HUF", "IDR", "ILS", "INR", "JPY", "KRW", "MXN", "MYR", "NOK", "NZD", "PHP", "PLN", "RON",
        "RUB", "SAR", "SEK", "SGD", "THB", "TRY", "TWD", "UAH", "USD", "VND", "ZAR",
    ];

    DEVISES_FIAT
        .iter()
        .find_map(|devise| {
            symbole
                .strip_suffix(devise)
                .filter(|crypto| !crypto.is_empty())
                .map(|crypto| format!("{crypto} / {devise}"))
        })
        .or_else(|| {
            symbole
                .strip_suffix("BTC")
                .filter(|crypto| !crypto.is_empty())
                .map(|crypto| format!("{crypto} / BTC"))
        })
        .unwrap_or_else(|| symbole.to_string())
}

/// Affiche un calendrier de sélection et met à jour la date choisie.
///
/// Entrées : contexte egui, titre/identifiant, état d'ouverture, mois affiché et valeur de date.
/// Sortie : met à jour la date au format `AAAA-MM-JJ` et ferme le calendrier après sélection.
fn afficher_calendrier(
    ctx: &egui::Context,
    titre: &str,
    id: &str,
    ouvert: &mut bool,
    mois: &mut NaiveDate,
    valeur: &mut String,
) {
    if !*ouvert {
        return;
    }

    let mut date_choisie = None;
    egui::Window::new(titre)
        .id(egui::Id::new(id))
        .open(ouvert)
        .resizable(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("‹").clicked() {
                    *mois = if mois.month() == 1 {
                        NaiveDate::from_ymd_opt(mois.year() - 1, 12, 1).unwrap()
                    } else {
                        NaiveDate::from_ymd_opt(mois.year(), mois.month() - 1, 1).unwrap()
                    };
                }
                let noms_mois = [
                    "janvier",
                    "février",
                    "mars",
                    "avril",
                    "mai",
                    "juin",
                    "juillet",
                    "août",
                    "septembre",
                    "octobre",
                    "novembre",
                    "décembre",
                ];
                ui.label(format!(
                    "{} {}",
                    noms_mois[mois.month0() as usize],
                    mois.year()
                ));
                if ui.button("›").clicked() {
                    *mois = if mois.month() == 12 {
                        NaiveDate::from_ymd_opt(mois.year() + 1, 1, 1).unwrap()
                    } else {
                        NaiveDate::from_ymd_opt(mois.year(), mois.month() + 1, 1).unwrap()
                    };
                }
            });

            let premier_jour = NaiveDate::from_ymd_opt(mois.year(), mois.month(), 1).unwrap();
            let premier_jour_mois_suivant = if mois.month() == 12 {
                NaiveDate::from_ymd_opt(mois.year() + 1, 1, 1).unwrap()
            } else {
                NaiveDate::from_ymd_opt(mois.year(), mois.month() + 1, 1).unwrap()
            };
            let dernier_jour = premier_jour_mois_suivant - Duration::days(1);
            let selection_actuelle = NaiveDate::parse_from_str(valeur, "%Y-%m-%d").ok();
            egui::Grid::new(id).num_columns(7).show(ui, |ui| {
                for jour in ["Lu", "Ma", "Me", "Je", "Ve", "Sa", "Di"] {
                    ui.strong(jour);
                }
                ui.end_row();

                let decalage = premier_jour.weekday().num_days_from_monday();
                for _ in 0..decalage {
                    ui.label("");
                }
                for jour in 1..=dernier_jour.day() {
                    let date = NaiveDate::from_ymd_opt(mois.year(), mois.month(), jour).unwrap();
                    let bouton = egui::Button::new(jour.to_string())
                        .selected(selection_actuelle == Some(date));
                    if ui.add(bouton).clicked() {
                        date_choisie = Some(date);
                    }
                    if date.weekday().num_days_from_monday() == 6 {
                        ui.end_row();
                    }
                }
            });
        });

    if let Some(date) = date_choisie {
        *valeur = date.format("%Y-%m-%d").to_string();
        *ouvert = false;
    }
}

/// Fenêtre de parcours des dossiers de la machine du moteur.
struct Navigateur {
    contenu: Option<ContenuDossier>,
    en_cours: bool,
}

/// De quoi (re)lancer le thread réseau vers un moteur.
pub struct ConnexionIhm {
    /// Adresse du moteur, partagée avec `main` pour annoncer la fermeture au bon serveur.
    pub adresse: Arc<Mutex<String>>,
    /// Intervalle de lecture de l'état.
    pub intervalle: std::time::Duration,
    /// Contexte egui, réveillé à chaque retour du thread réseau.
    pub contexte: egui::Context,
    /// Adresse du serveur interne en mode `--local` (proposée dans la liste, jamais retenue).
    pub adresse_interne: Option<String>,
}

pub struct ApplicationCryptobot {
    /// Canaux vers le thread réseau.
    client: ClientMoteur,
    connexion: ConnexionIhm,
    /// Saisie du menu « Moteur ».
    saisie_adresse: String,
    /// Erreur de la dernière saisie d'adresse.
    erreur_adresse: Option<String>,
    /// Serveurs retenus dans `.predict_connect`.
    serveurs: ServeursConnus,
    /// Dernier signal de chaque paire, triées par symbole.
    pub paires: BTreeMap<String, SignalVisuel>,
    pub journal_alertes: Vec<SignalVisuel>,

    // Nouveaux champs pour le choix du mode et le calibrage
    pub mode_actif: ModeExecution,
    pub date_debut: String,
    pub date_fin: String,
    date_debut_mois: NaiveDate,
    date_fin_mois: NaiveDate,
    calendrier_debut_ouvert: bool,
    calendrier_fin_ouvert: bool,
    pub chemin_fichier_test: String,
    /// Paramètres de calcul modifiables ; envoyés au moteur à chaque (re)lancement.
    pub parametrages: Parametrages,
    fournisseurs: Vec<Fournisseur>,
    /// Paramétrages tels qu'ils ont été sauvegardés pour la dernière fois.
    parametrages_sauvegardes: Parametrages,
    /// Portée (défaut ou paire) actuellement éditée dans la barre de paramètres.
    portee: Portee,
    /// Réglage copié, prêt à être collé sur une paire (libellé de la source, réglage).
    presse_papiers: Option<(String, ConfigurationStrategie)>,
    /// Fenêtre « Copier vers… » ouverte, avec les paires cochées.
    copie_vers: Option<HashSet<String>>,
    /// Dernier message concernant les réglages (copie, sauvegarde…).
    message_reglages: String,
    symboles_test_disponibles: Vec<String>,
    symboles_test: HashSet<String>,
    /// Instance du moteur connue (`None` tant qu'aucun état n'a été reçu).
    instance: Option<u64>,
    /// Génération affichée, attribuée par le moteur.
    generation: Option<u64>,
    /// Les états de génération inférieure sont ignorés (session remplacée par l'IHM).
    generation_min: u64,
    /// Vrai si la dernière lecture de l'état a réussi.
    connecte: bool,
    erreur_reseau: Option<String>,
    /// Dernier statut reçu du moteur, pour ne reprendre que ses changements.
    dernier_statut_moteur: Option<String>,
    pub statut: String,
    /// Alerte cliquée dans le journal : sa paire affiche les données de cette alerte.
    pub selection: Option<SignalVisuel>,
    /// Messages reçus du flux en direct depuis le lancement de la session.
    nb_messages: u64,
    dernier_message: Option<Instant>,
    /// Dernière occupation CPU/mémoire publiée par le serveur.
    ressources: Option<RessourcesServeur>,
    navigateur: Option<Navigateur>,
    erreur_dialogue: Option<String>,
    /// Notifications Telegram cochées dans l'IHM.
    notifications: ChoixNotifications,
    /// Dernier choix publié par le moteur, pour ne reprendre que ses changements (une
    /// lecture partie avant l'envoi d'un nouveau choix ne doit pas le décocher).
    notifications_moteur: Option<ChoixNotifications>,
    /// Vrai si le moteur a un jeton et un chat Telegram.
    telegram_configure: bool,
    /// Vue affichée, changée à chaud depuis l'en-tête.
    vue: Vue,
    /// Vue à retrouver en quittant la vue Mini.
    vue_precedente: Vue,
    /// Types d'alerte affichés dans le journal.
    filtre_alertes: FiltreAlertes,
    /// Moment de la dernière copie du journal, pour confirmer la copie quelques secondes.
    journal_copie: Option<Instant>,
    /// Vue dont la palette est appliquée (`None` : à appliquer).
    theme_applique: Option<Vue>,
    /// Taille de la fenêtre avant le passage en vue Mini.
    taille_normale: Option<egui::Vec2>,
    /// Vrai tant que la taille et le niveau de la fenêtre de départ restent à régler.
    fenetre_a_regler: bool,
    /// Barre des réglages dépliée.
    reglages_ouverts: bool,
    /// Paire dont le détail est ouvert.
    paire_choisie: Option<String>,
    /// Derniers prix reçus de chaque paire (mini-courbes).
    historique_prix: HashMap<String, VecDeque<f64>>,
}

/// Liste triée des paires proposées : celles suivies et celles qui ont un réglage propre.
fn symboles_disponibles(symboles: &[String], parametrages: &Parametrages) -> Vec<String> {
    let mut liste: Vec<String> = symboles
        .iter()
        .chain(parametrages.paires.keys())
        .map(|s| s.to_uppercase())
        .collect();
    liste.sort_unstable();
    liste.dedup();
    liste
}

/// Dossier parent d'un chemin saisi, quel que soit le séparateur ; vide s'il n'y en a pas.
fn dossier_de(chemin: &str) -> String {
    match chemin.rfind(['/', '\\']) {
        Some(0) => chemin[..1].to_string(),
        Some(index) => chemin[..index].to_string(),
        None => String::new(),
    }
}

/// Joint un nom à un dossier du moteur avec le séparateur que ce dossier utilise.
fn joindre(dossier: &str, nom: &str) -> String {
    let separateur = if dossier.contains('\\') && !dossier.contains('/') {
        '\\'
    } else {
        '/'
    };
    if dossier.ends_with(separateur) {
        format!("{dossier}{nom}")
    } else {
        format!("{dossier}{separateur}{nom}")
    }
}

impl ApplicationCryptobot {
    /// Construit l'IHM ; les réglages fournis servent jusqu'au premier état reçu du moteur.
    ///
    /// Entrées : paramétrages, fournisseurs et symboles par défaut, canaux du thread réseau.
    /// Sortie : application initialisée, en attente du premier état du moteur.
    pub fn new(
        parametrages: Parametrages,
        fournisseurs: Vec<Fournisseur>,
        symboles: Vec<String>,
        connexion: ConnexionIhm,
    ) -> Self {
        let client = Self::demarrer_client(&connexion);
        let saisie_adresse = if connexion.adresse_interne.is_some() {
            String::new()
        } else {
            connexion
                .adresse
                .lock()
                .map(|a| a.clone())
                .unwrap_or_default()
        };
        Self {
            connexion,
            saisie_adresse,
            erreur_adresse: None,
            serveurs: ServeursConnus::charger(&crate::serveurs::chemin_fichier()),
            parametrages_sauvegardes: parametrages.clone(),
            symboles_test: symboles.iter().map(|s| s.to_uppercase()).collect(),
            symboles_test_disponibles: symboles_disponibles(&symboles, &parametrages),
            parametrages,
            fournisseurs,
            portee: Portee::Generique,
            presse_papiers: None,
            copie_vers: None,
            message_reglages: String::new(),
            client,
            paires: BTreeMap::new(),
            journal_alertes: Vec::new(),
            mode_actif: ModeExecution::TempsReel,
            date_debut: "2026-01-01".to_string(),
            date_fin: "2026-02-01".to_string(),
            date_debut_mois: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            date_fin_mois: NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
            calendrier_debut_ouvert: false,
            calendrier_fin_ouvert: false,
            chemin_fichier_test: "historique.json".to_string(),
            instance: None,
            generation: None,
            generation_min: 0,
            connecte: false,
            erreur_reseau: None,
            dernier_statut_moteur: None,
            statut: String::new(),
            selection: None,
            nb_messages: 0,
            dernier_message: None,
            ressources: None,
            navigateur: None,
            erreur_dialogue: None,
            notifications: ChoixNotifications::default(),
            notifications_moteur: None,
            telegram_configure: false,
            vue: Vue::charger(),
            vue_precedente: Vue::Cockpit,
            filtre_alertes: FiltreAlertes::charger(),
            journal_copie: None,
            theme_applique: None,
            taille_normale: None,
            fenetre_a_regler: true,
            reglages_ouverts: false,
            paire_choisie: None,
            historique_prix: HashMap::new(),
        }
    }

    /// Lance un thread réseau vers l'adresse courante de la connexion.
    fn demarrer_client(connexion: &ConnexionIhm) -> ClientMoteur {
        let adresse = connexion
            .adresse
            .lock()
            .map(|a| a.clone())
            .unwrap_or_default();
        let contexte = connexion.contexte.clone();
        crate::client::demarrer(adresse, connexion.intervalle, move || {
            contexte.request_repaint()
        })
    }

    /// Adresse du moteur actuellement interrogé.
    fn adresse(&self) -> String {
        self.connexion
            .adresse
            .lock()
            .map(|a| a.clone())
            .unwrap_or_default()
    }

    /// Quitte le moteur courant et se connecte à un autre ; l'affichage repart de zéro et
    /// les réglages du nouveau moteur remplacent ceux affichés dès son premier état.
    ///
    /// Entrées : adresse normalisée et `true` pour la retenir dans `.predict_connect`.
    fn changer_de_serveur(&mut self, adresse: String, retenir: bool) {
        if retenir {
            self.serveurs.utiliser(&adresse);
            if let Err(erreur) = self
                .serveurs
                .enregistrer(&crate::serveurs::chemin_fichier())
            {
                tracing::warn!("Serveurs récents non enregistrés : {erreur}");
            }
        }
        if adresse == self.adresse() {
            return;
        }
        tracing::info!("IHM : connexion au moteur {adresse}");
        // Le thread réseau traite la fermeture en file avant de s'arrêter (canal fermé).
        let _ = self.client.requetes.send(RequeteIhm::FermetureIhm);
        if let Ok(mut courante) = self.connexion.adresse.lock() {
            *courante = adresse;
        }
        self.client = Self::demarrer_client(&self.connexion);

        self.instance = None;
        self.generation = None;
        self.generation_min = 0;
        self.connecte = false;
        self.erreur_reseau = None;
        self.dernier_statut_moteur = None;
        self.paires.clear();
        self.historique_prix.clear();
        self.journal_alertes.clear();
        self.selection = None;
        self.statut.clear();
        self.nb_messages = 0;
        self.dernier_message = None;
        self.ressources = None;
        self.navigateur = None;
        self.notifications_moteur = None;
        self.telegram_configure = false;
        self.message_reglages.clear();
    }

    /// Menu « Moteur » : adresse du serveur, saisie d'une autre adresse et serveurs récents.
    /// Reste utilisable quand le moteur ne répond pas.
    fn menu_serveur(&mut self, ui: &mut egui::Ui) {
        let adresse = self.adresse();
        let interne = self.connexion.adresse_interne.clone();
        let libelle = if interne.as_deref() == Some(adresse.as_str()) {
            "moteur local".to_string()
        } else {
            adresse.clone()
        };
        let couleur = match (self.connecte, self.instance.is_some()) {
            (true, _) => egui::Color32::GREEN,
            (false, true) => egui::Color32::RED,
            (false, false) => egui::Color32::GRAY,
        };
        vues::point(ui, couleur);
        let mut choisi: Option<(String, bool)> = None;
        let mut oublie: Option<String> = None;
        ui.menu_button(format!("🖧 Moteur : {libelle}"), |ui| {
            ui.set_min_width(300.0);
            ui.label("Adresse du moteur (IP:port ou nom, port 8765 par défaut) :");
            let reponse = ui.add(
                egui::TextEdit::singleline(&mut self.saisie_adresse)
                    .hint_text("192.168.1.128:8765")
                    .desired_width(f32::INFINITY),
            );
            let entree = reponse.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("🔌 Se connecter").clicked() || entree {
                match normaliser_adresse(&self.saisie_adresse) {
                    Ok(normalisee) => {
                        self.saisie_adresse = normalisee.clone();
                        choisi = Some((normalisee, true));
                    }
                    Err(erreur) => self.erreur_adresse = Some(erreur),
                }
            }
            if let Some(erreur) = &self.erreur_adresse {
                ui.label(egui::RichText::new(erreur).color(egui::Color32::LIGHT_RED));
            }

            if interne.is_some() || !self.serveurs.recents.is_empty() {
                ui.separator();
                ui.label(egui::RichText::new("Serveurs récents").weak());
            }
            if let Some(interne) = &interne {
                let actif = *interne == adresse;
                if ui
                    .selectable_label(actif, "🏠 Moteur local (ce processus)")
                    .clicked()
                {
                    choisi = Some((interne.clone(), false));
                }
            }
            for serveur in &self.serveurs.recents {
                ui.horizontal(|ui| {
                    if ui
                        .small_button("✖")
                        .on_hover_text("Retirer de la liste")
                        .clicked()
                    {
                        oublie = Some(serveur.clone());
                    }
                    if ui.selectable_label(*serveur == adresse, serveur).clicked() {
                        choisi = Some((serveur.clone(), true));
                    }
                });
            }
        });
        if let Some(serveur) = oublie {
            self.serveurs.oublier(&serveur);
            if let Err(erreur) = self
                .serveurs
                .enregistrer(&crate::serveurs::chemin_fichier())
            {
                tracing::warn!("Serveurs récents non enregistrés : {erreur}");
            }
        }
        if let Some((serveur, retenir)) = choisi {
            self.erreur_adresse = None;
            self.changer_de_serveur(serveur, retenir);
            ui.close();
        }
    }

    /// Vide le canal des retours du thread réseau et met l'état à jour.
    fn recevoir(&mut self) {
        while let Ok(retour) = self.client.retours.try_recv() {
            match retour {
                RetourReseau::Etat(Ok(etat)) => self.appliquer_etat(*etat),
                RetourReseau::Etat(Err(erreur)) => {
                    self.connecte = false;
                    self.erreur_reseau = Some(erreur);
                }
                RetourReseau::Reponse(Ok(reponse)) => self.appliquer_reponse(reponse),
                RetourReseau::Reponse(Err(erreur)) => {
                    // La commande n'a pas abouti : la session affichée reste valable.
                    self.generation_min = 0;
                    if let Some(navigateur) = &mut self.navigateur {
                        navigateur.en_cours = false;
                    }
                    self.ajouter_erreur(erreur);
                }
            }
        }
    }

    /// Remplace l'affichage par l'instantané reçu du moteur et intègre ses nouveaux événements.
    fn appliquer_etat(&mut self, etat: EtatMoteur) {
        self.connecte = true;
        self.erreur_reseau = None;
        self.ressources = etat.ressources;
        self.telegram_configure = etat.telegram_configure;
        if self.notifications_moteur != Some(etat.notifications) {
            self.notifications = etat.notifications;
            self.notifications_moteur = Some(etat.notifications);
        }

        if self.instance != Some(etat.instance) {
            if self.instance.is_none() {
                // Premier contact : les réglages du moteur remplacent ceux par défaut.
                self.symboles_test_disponibles =
                    symboles_disponibles(&etat.symboles, &etat.parametrages);
                self.symboles_test = etat.symboles.iter().map(|s| s.to_uppercase()).collect();
                self.parametrages_sauvegardes = etat.parametrages.clone();
                self.parametrages = etat.parametrages.clone();
            }
            self.instance = Some(etat.instance);
            self.generation = None;
            self.generation_min = 0;
        }
        if etat.generation < self.generation_min {
            return; // ancienne session, remplacée par une commande de cette IHM
        }
        if self.generation != Some(etat.generation) {
            // Nouvelle session (lancée par cette IHM ou par une autre).
            self.generation = Some(etat.generation);
            self.mode_actif = etat.mode;
            self.fournisseurs = etat.fournisseurs;
            self.journal_alertes.clear();
            self.selection = None;
            self.dernier_statut_moteur = None;
        }

        self.paires = etat
            .paires
            .into_iter()
            .map(|signal| (signal.symbole.clone(), signal))
            .collect();
        for (symbole, signal) in &self.paires {
            let points = self.historique_prix.entry(symbole.clone()).or_default();
            if points.back() != Some(&signal.prix) && signal.prix > 0.0 {
                points.push_back(signal.prix);
                if points.len() > vues::POINTS_COURBE {
                    points.pop_front();
                }
            }
        }
        self.nb_messages = etat.nb_messages;
        self.dernier_message = etat
            .dernier_message_il_y_a_ms
            .and_then(|ms| Instant::now().checked_sub(std::time::Duration::from_millis(ms)));
        if etat.statut != self.dernier_statut_moteur {
            if let Some(statut) = &etat.statut {
                self.statut = statut.clone();
            }
            self.dernier_statut_moteur = etat.statut;
        }
        for evenement in etat.evenements {
            match evenement.contenu {
                ContenuEvenement::Alerte(signal) => {
                    self.journal_alertes.insert(0, signal);
                    self.journal_alertes.truncate(JOURNAL_ALERTES_MAX);
                }
                ContenuEvenement::Info(texte) => self.message_reglages = texte,
                ContenuEvenement::Erreur(texte) | ContenuEvenement::Echec(texte) => {
                    self.ajouter_erreur(texte);
                }
            }
        }
    }

    /// Traite la réponse du moteur à une requête de l'IHM.
    fn appliquer_reponse(&mut self, reponse: ReponseMoteur) {
        match reponse {
            ReponseMoteur::Resultat {
                succes: true,
                generation: Some(generation),
                ..
            } => self.generation_min = generation,
            ReponseMoteur::Resultat {
                succes: true,
                message,
                ..
            } => self.message_reglages = message,
            ReponseMoteur::Resultat {
                succes: false,
                message,
                ..
            } => {
                self.generation_min = 0;
                self.ajouter_erreur(message);
            }
            ReponseMoteur::ContenuDossier(contenu) => {
                if let Some(navigateur) = &mut self.navigateur {
                    navigateur.contenu = Some(contenu);
                    navigateur.en_cours = false;
                }
            }
            ReponseMoteur::Etat(_) => {}
        }
    }

    /// Ajoute un message à la fenêtre d'erreur (ouverte si besoin).
    fn ajouter_erreur(&mut self, texte: String) {
        if let Some(erreur) = &mut self.erreur_dialogue {
            erreur.push('\n');
            erreur.push_str(&texte);
        } else {
            self.erreur_dialogue = Some(texte);
        }
    }

    /// Efface toutes les valeurs affichées et invalide les signaux encore en transit.
    ///
    /// Entrée : état courant de l'application.
    /// Sortie : incrémente la génération et vide les données d'affichage.
    fn reinitialiser(&mut self) {
        // Les états de la session courante qui arrivent encore sont ignorés.
        self.generation_min = self.generation.map_or(0, |g| g + 1);
        self.paires.clear();
        self.historique_prix.clear();
        self.journal_alertes.clear();
        self.selection = None;
        self.statut.clear();
        self.nb_messages = 0;
        self.dernier_message = None;
    }

    /// Vrai si le flux en direct a donné des nouvelles depuis moins d'une minute.
    fn flux_vivant(&self) -> bool {
        self.dernier_message
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(60))
    }

    /// Passe à une autre vue sans relancer le client.
    ///
    /// Entrées : contexte egui et vue voulue.
    /// Sortie : aucune ; la fenêtre rétrécit et passe au premier plan pour la vue Mini, et
    /// reprend sa taille en la quittant. Le choix est retenu pour le prochain lancement.
    fn changer_de_vue(&mut self, ctx: &egui::Context, nouvelle: Vue) {
        if nouvelle == self.vue {
            return;
        }
        if nouvelle == Vue::Mini {
            self.vue_precedente = self.vue;
            self.taille_normale = ctx.input(|i| i.viewport().inner_rect).map(|r| r.size());
            self.regler_fenetre(ctx, true);
        } else if self.vue == Vue::Mini {
            self.regler_fenetre(ctx, false);
        }
        self.vue = nouvelle;
        self.vue.enregistrer();
    }

    /// Taille et niveau de la fenêtre : petite et au premier plan pour la vue Mini.
    fn regler_fenetre(&self, ctx: &egui::Context, mini: bool) {
        let (taille, niveau) = if mini {
            (vues::TAILLE_MINI, egui::WindowLevel::AlwaysOnTop)
        } else {
            (
                self.taille_normale.unwrap_or(vues::TAILLE_NORMALE),
                egui::WindowLevel::Normal,
            )
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(taille));
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(niveau));
    }

    /// Transmet une requête au thread réseau.
    ///
    /// Entrée : requête pour le moteur.
    /// Sortie : `true` si elle part ; sinon le statut signale que le moteur est injoignable.
    fn envoyer(&mut self, requete: RequeteIhm) -> bool {
        if !self.connecte {
            self.statut = "Moteur injoignable : commande non envoyée.".to_string();
            return false;
        }
        if self.client.requetes.send(requete).is_err() {
            self.statut = "Thread réseau arrêté : redémarrez l'IHM.".to_string();
            return false;
        }
        true
    }

    /// Menu de choix des notifications Telegram ; chaque changement est envoyé au moteur, qui
    /// l'applique et l'enregistre dans son `config.toml`.
    fn menu_notifications(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("🔔 Telegram", |ui| {
            if !self.telegram_configure {
                ui.label(
                    egui::RichText::new(
                        "Telegram non configuré sur le moteur :\nle choix est enregistré, rien n'est envoyé.",
                    )
                    .weak(),
                );
                ui.separator();
            }
            let mut choix = self.notifications;
            let mut modifie = false;
            for (coche, libelle) in [
                (&mut choix.demarrage, "🚀 Démarrage du moteur"),
                (&mut choix.arret, "🛑 Arrêt du moteur"),
                (&mut choix.presence_ihm, "🖥 Connexion / déconnexion des IHM"),
                (&mut choix.retournements, "🔴 Retournement baissier confirmé (action)"),
                (&mut choix.reprise, "🔵 Reprise confirmée (action)"),
                (&mut choix.vigilance, "⚠ Vigilance / reprise possible (information)"),
                (&mut choix.vigilance_generale, "🟠 Vigilance générale (information)"),
            ] {
                modifie |= ui.checkbox(coche, libelle).changed();
            }
            if modifie
                && self.envoyer(RequeteIhm::ChoisirNotifications {
                    notifications: choix,
                })
            {
                self.notifications = choix;
            }
            ui.separator();
            if ui
                .add_enabled(self.connecte, egui::Button::new("📨 Envoyer un message de test"))
                .on_hover_text("Le moteur envoie aussitôt un message, même si les cases sont décochées")
                .clicked()
                && self.envoyer(RequeteIhm::TesterTelegram)
            {
                self.message_reglages = "Envoi du message Telegram de test...".to_string();
                ui.close();
            }
        });
    }

    /// Ouvre (ou met à jour) le navigateur sur un dossier de la machine du moteur.
    ///
    /// Entrée : chemin du dossier ; vide = dossier de travail du moteur.
    fn parcourir(&mut self, chemin: String) {
        let navigateur = self.navigateur.get_or_insert(Navigateur {
            contenu: None,
            en_cours: false,
        });
        navigateur.en_cours = true;
        if !self.envoyer(RequeteIhm::ListerDossier { chemin })
            && let Some(navigateur) = &mut self.navigateur
        {
            navigateur.en_cours = false;
        }
    }

    /// Affiche la fenêtre de choix d'un fichier `.json` sur la machine du moteur.
    ///
    /// Entrée : contexte egui.
    /// Sortie : met à jour le chemin du fichier de test ou demande un autre dossier.
    fn afficher_navigateur(&mut self, ctx: &egui::Context) {
        let Some(navigateur) = &self.navigateur else {
            return;
        };
        let mut ouverte = true;
        let mut aller_vers: Option<String> = None;
        let mut fichier_choisi: Option<String> = None;
        egui::Window::new("Fichiers du moteur")
            .id(egui::Id::new("navigateur_moteur"))
            .open(&mut ouverte)
            .collapsible(false)
            .default_size([520.0, 400.0])
            .show(ctx, |ui| {
                let contenu = navigateur.contenu.as_ref();
                ui.horizontal(|ui| {
                    let parent = contenu.and_then(|c| c.parent.clone());
                    if ui
                        .add_enabled(parent.is_some(), egui::Button::new("⬆ Parent"))
                        .clicked()
                    {
                        aller_vers = parent;
                    }
                    if ui
                        .button("🏠 Dossier du moteur")
                        .on_hover_text("Dossier de travail du moteur")
                        .clicked()
                    {
                        aller_vers = Some(String::new());
                    }
                    if navigateur.en_cours {
                        ui.spinner();
                    }
                });
                let Some(contenu) = contenu else {
                    ui.label("Lecture du dossier…");
                    return;
                };
                ui.label(egui::RichText::new(&contenu.chemin).monospace());
                if let Some(erreur) = &contenu.erreur {
                    ui.label(egui::RichText::new(erreur).color(egui::Color32::LIGHT_RED));
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for dossier in &contenu.dossiers {
                            if ui
                                .selectable_label(false, format!("📁 {dossier}"))
                                .clicked()
                            {
                                aller_vers = Some(joindre(&contenu.chemin, dossier));
                            }
                        }
                        for fichier in &contenu.fichiers_json {
                            if ui
                                .selectable_label(false, format!("📄 {fichier}"))
                                .clicked()
                            {
                                fichier_choisi = Some(joindre(&contenu.chemin, fichier));
                            }
                        }
                        if contenu.erreur.is_none()
                            && contenu.dossiers.is_empty()
                            && contenu.fichiers_json.is_empty()
                        {
                            ui.label("Aucun sous-dossier ni fichier .json.");
                        }
                        if contenu.tronque {
                            ui.label(
                                egui::RichText::new("Liste tronquée.").color(egui::Color32::GRAY),
                            );
                        }
                    });
            });
        if let Some(chemin) = fichier_choisi {
            self.chemin_fichier_test = chemin;
            self.navigateur = None;
        } else if !ouverte {
            self.navigateur = None;
        } else if let Some(chemin) = aller_vers {
            self.parcourir(chemin);
        }
    }

    /// Change de mode : tout est réinitialisé ; temps réel et simulation démarrent aussitôt,
    /// les modes de test attendent le clic sur « Charger & Lancer ».
    ///
    /// Entrée : mode sélectionné dans l'IHM.
    /// Sortie : réinitialise les valeurs et démarre le mode ou demande l'arrêt du moteur.
    fn changer_de_mode(&mut self) {
        self.reinitialiser();
        match self.mode_actif {
            ModeExecution::TempsReel | ModeExecution::Simulation => self.lancer(),
            ModeExecution::BacktestPeriode | ModeExecution::BacktestFichier => {
                let _ = self.envoyer(RequeteIhm::Arreter {
                    mode: self.mode_actif,
                });
                self.statut =
                    "Renseignez les paramètres puis cliquez sur « Charger & Lancer ».".to_string();
            }
        }
    }

    /// Envoie au moteur une commande de démarrage avec la sélection et les réglages actuels.
    ///
    /// Entrée : état courant de l'IHM.
    /// Sortie : transmet une commande de démarrage via le canal configuré.
    fn lancer(&mut self) {
        let _ = self.envoyer(RequeteIhm::Demarrer {
            mode: self.mode_actif,
            date_debut: self.date_debut.clone(),
            date_fin: self.date_fin.clone(),
            chemin_fichier: self.chemin_fichier_test.clone(),
            symboles_test: self
                .symboles_test_disponibles
                .iter()
                .filter(|s| self.symboles_test.contains(&s.to_uppercase()))
                .cloned()
                .collect(),
            parametrages: self.parametrages.clone(),
            fournisseurs: self.fournisseurs.clone(),
        });
    }

    /// Exécute une action sur les réglages (copie, collage, retour au défaut, sauvegarde).
    ///
    /// Entrée : action demandée depuis la barre de paramètres ou une carte de paire.
    /// Sortie : met à jour les paramétrages, le presse-papiers et le message affiché.
    fn executer_action_reglages(&mut self, action: ActionReglages) {
        match action {
            ActionReglages::Copier(portee) => {
                let libelle = libelle_portee(&portee);
                self.presse_papiers = Some((libelle.clone(), self.parametrages.lire(&portee)));
                self.message_reglages = format!("📋 Réglages « {libelle} » copiés.");
            }
            ActionReglages::Coller(portee) => {
                if let Some((source, reglage)) = self.presse_papiers.clone() {
                    self.parametrages.ecrire(&portee, reglage);
                    self.message_reglages = format!(
                        "📥 Réglages « {source} » collés sur « {} ».",
                        libelle_portee(&portee)
                    );
                }
            }
            ActionReglages::CopierVers(source, cibles) => {
                self.parametrages.copier(&source, &cibles);
                self.message_reglages = format!(
                    "⇉ Réglages « {} » copiés vers {} paire(s).",
                    libelle_portee(&source),
                    cibles.len()
                );
            }
            ActionReglages::RevenirAuDefaut(portee) => {
                self.parametrages.reinitialiser(&portee);
                self.message_reglages = format!(
                    "↺ « {} » suit de nouveau le défaut.",
                    libelle_portee(&portee)
                );
            }
            ActionReglages::Sauvegarder => {
                if let Err(erreur) = self.parametrages.valider() {
                    self.erreur_dialogue = Some(format!("Réglages invalides : {erreur}"));
                    return;
                }
                let envoyee = self.envoyer(RequeteIhm::SauvegarderParametrages {
                    parametrages: self.parametrages.clone(),
                });
                if envoyee {
                    self.message_reglages = "Sauvegarde en cours...".to_string();
                    self.parametrages_sauvegardes = self.parametrages.clone();
                }
            }
        }
    }
}

/// Action demandée sur les réglages des indicateurs.
enum ActionReglages {
    Copier(Portee),
    Coller(Portee),
    CopierVers(Portee, Vec<String>),
    RevenirAuDefaut(Portee),
    Sauvegarder,
}

/// Libellé affiché pour une portée de réglage.
///
/// Entrée : portée.
/// Sortie : « Défaut » ou le symbole de la paire.
fn libelle_portee(portee: &Portee) -> String {
    match portee {
        Portee::Generique => "Défaut".to_string(),
        Portee::Paire(symbole) => symbole.clone(),
    }
}

// ---------------------------------------------------------------------------
// Descriptions affichées au survol des indicateurs et des réglages.
// ---------------------------------------------------------------------------

const AIDE_EMA: &str = "EMA (moyenne mobile exponentielle) des clôtures.\n\
    Tendance de fond : hausse si la clôture est au-dessus de l'EMA, baisse si elle est en dessous.\n\
    Indicateur de confirmation, lent par nature : il valide un retournement déjà engagé.";
const AIDE_SUPERTREND: &str = "Supertrend : ligne de suivi placée à ATR × multiplicateur sous le prix \
    (hausse) ou au-dessus (baisse), qui ne bascule que si la clôture la franchit.\n\
    Activé, il doit confirmer le sens de l'EMA ; sinon la tendance est neutre.";
const AIDE_ADX: &str = "ADX (Average Directional Index) : force de la tendance, de 0 à 100, sans son sens.\n\
    Au-dessus du seuil, le marché suit une direction ; en dessous, il oscille sans direction \
    et les signaux sont peu fiables.";
const AIDE_MODE_ADX: &str = "Critère ADX exigé pour confirmer un retournement :\n\
    • seuil : ADX ≥ seuil ;\n\
    • DI+/DI− : ADX ≥ seuil et la ligne directionnelle du sens de la tendance domine \
    (DI− > DI+ pour une baisse) ;\n\
    • pente : ADX en hausse sur les 3 dernières bougies, même sous le seuil \
    (détecte plus tôt une tendance naissante).";
const AIDE_VOLUME: &str = "Volume de la bougie comparé à sa moyenne mobile (SMA).\n\
    Une cassure de volume (ratio ≥ multiplicateur) montre que le mouvement est soutenu \
    par une vraie participation du marché.\n\
    Décoché, le critère n'est plus exigé pour la confirmation (réglage conseillé depuis le \
    backtest 2020-2026 : le filtre ×1,5 retardait trop les alertes).\n\
    Sans objet pour une paire calculée (pas de volume propre).";
const AIDE_SIGNAUX_PRECOCES: &str = "Signaux de détection précoce : ils réagissent avant la confirmation \
    (EMA, Supertrend, ADX, volume) et donnent les niveaux 👀 Observation puis ⚠ Vigilance.\n\
    Désactivés, seuls les retournements confirmés sont signalés.";
const AIDE_RSI: &str = "RSI (Relative Strength Index), de 0 à 100 : vitesse des variations récentes.\n\
    Au-dessus de 70 le marché est suracheté, en dessous de 30 il est survendu.\n\
    Sert à repérer les divergences avec le prix.";
const AIDE_PIVOT: &str = "Pivots : plus hauts et plus bas locaux. Une bougie est un pivot si elle dépasse \
    ce nombre de bougies de chaque côté.\n\
    Un pivot n'est connu qu'après ce nombre de bougies : plus la fenêtre est petite, \
    plus la détection est rapide mais bruitée.";
const AIDE_ECART: &str = "Écart extrême (chandelier) : la clôture s'éloigne de plus de k × ATR du plus haut \
    (baisse) ou du plus bas (hausse) des N dernières bougies.\n\
    N sert aussi de période à l'ATR (amplitude moyenne d'une bougie).";
const AIDE_VALIDITE: &str = "Nombre de bougies pendant lesquelles une divergence RSI ou un croisement DI \
    reste compté comme signal actif.\n\
    Sert aussi de récence pour la vigilance générale.";
const AIDE_MIN_SIGNAUX: &str = "Nombre de signaux précoces concordants (même sens) nécessaires pour passer \
    de 👀 Observation à ⚠ Vigilance.";
const AIDE_NIVEAUX: &str = "Niveaux d'alerte, du plus calme au plus fort :\n\
    🟢 Calme : aucun signal contraire à la tendance confirmée.\n\
    👀 Observation : au moins un signal précoce contraire.\n\
    ⚠ Vigilance : assez de signaux précoces concordants (🔵 pour une reprise à la hausse).\n\
    🟠 Vigilance générale : plusieurs paires d'exposition basculent ensemble.\n\
    🔴 Retournement confirmé : EMA, Supertrend, ADX et volume réunis (🔵 pour une reprise).";
const AIDE_TENDANCE_CONFIRMEE: &str = "Dernier sens dans lequel tous les critères de confirmation \
    (EMA, Supertrend, ADX, volume) ont été réunis.\n\
    Les signaux précoces sont lus par rapport à lui : en tendance haussière confirmée, \
    seuls les signaux de baisse comptent, et inversement.";
const AIDE_SCORE: &str = "Somme des critères de confirmation : EMA/Supertrend 40 + ADX 30 + volume 30.\n\
    Score à 0 si la tendance de fond est neutre. Une paire calculée n'a pas de volume : \
    son score plafonne à 70 (sa confirmation se passe du volume).\n\
    Alerte de score si le seuil réglé est atteint.";

/// Description d'une famille de paires.
///
/// Entrée : famille.
/// Sortie : texte affiché au survol du titre de la famille.
fn aide_famille(famille: TypePaire) -> &'static str {
    match famille {
        TypePaire::Exposition => {
            "Prix en euros : le marché monte-t-il ou baisse-t-il en valeur absolue ?\n\
             Si plusieurs de ces paires passent en vigilance dans le même sens, \
             une 🟠 vigilance générale est diffusée."
        }
        TypePaire::Rotation => {
            "Altcoin / BTC, calculé à partir des prix en euros : l'altcoin fait-il mieux ou moins \
             bien que le BTC ?\n\
             Une baisse signifie que l'altcoin faiblit face au BTC (piste : revenir au BTC). \
             Toutes ces paires en baisse déclenchent aussi la vigilance générale."
        }
        TypePaire::Refuge => {
            "Or tokenisé (PAXG) : l'or fait-il mieux que le BTC ?\n\
             PAXG/EUR n'est cotée que sur Kraken en temps réel ; en test, elle est reconstruite \
             par PAXG/BTC × BTC/EUR de Binance."
        }
    }
}

/// Description d'un signal précoce avec les réglages de la paire.
///
/// Entrées : signal et réglages de détection.
/// Sortie : texte affiché au survol.
fn aide_signal(signal: SignalPrecoce, d: &ConfigurationDetection) -> String {
    match signal {
        SignalPrecoce::Structure => format!(
            "Cassure de structure : la clôture passe sous le dernier plus bas local (baisse) \
             ou au-dessus du dernier plus haut local (hausse).\n\
             Pivots de {} bougies de chaque côté. Premier signe qu'une suite de sommets \
             et de creux s'interrompt.",
            d.fenetre_pivot
        ),
        SignalPrecoce::EcartExtreme => format!(
            "Écart extrême : la clôture est à plus de {} × ATR du plus haut (baisse) ou du plus bas \
             (hausse) des {} dernières bougies.\n\
             Repère un recul anormalement fort par rapport à la volatilité habituelle.",
            d.multiplicateur_ecart, d.periode_ecart
        ),
        SignalPrecoce::Divergence => format!(
            "Divergence RSI : le prix fait un plus haut plus haut mais le RSI {} un plus haut plus bas \
             (baisse), ou l'inverse sur les creux (hausse).\n\
             L'élan s'essouffle avant le prix. Valable {} bougies.",
            d.periode_rsi, d.validite
        ),
        SignalPrecoce::CroisementDi => format!(
            "Croisement DI : la ligne directionnelle négative (DI−) passe au-dessus de la positive \
             (DI+) pour une baisse, ou l'inverse pour une hausse.\n\
             Change de sens bien avant l'EMA. Valable {} bougies.",
            d.validite
        ),
    }
}

/// Flèche d'un sens d'alerte.
fn fleche(direction: DirectionAlerte) -> &'static str {
    match direction {
        DirectionAlerte::Hausse => "📈",
        DirectionAlerte::Baisse => "📉",
    }
}

/// Texte d'un niveau d'alerte (icône et libellé).
fn texte_niveau(signal: &SignalVisuel) -> String {
    // Le sélecteur de variante (U+FE0F, après ⚠) n'existe pas dans les polices d'egui.
    let icone = signal
        .niveau
        .icone(signal.direction_alerte)
        .replace('\u{FE0F}', "");
    format!("{icone} {}", signal.niveau.libelle(signal.direction_alerte))
}

/// Ligne « libellé : valeur  état » dont tout le contenu affiche la description au survol.
///
/// Entrées : interface, libellé avec sa valeur, état éventuel (texte, couleur) et description.
/// Sortie : aucune.
fn ligne_indicateur(
    ui: &mut egui::Ui,
    texte: String,
    etat: Option<(&str, egui::Color32)>,
    aide: &str,
) {
    ui.horizontal(|ui| {
        ui.label(texte).on_hover_text(aide);
        if let Some((etat, couleur)) = etat {
            ui.label(egui::RichText::new(etat).color(couleur))
                .on_hover_text(aide);
        }
    });
}

/// Affiche tous les indicateurs d'une paire : niveau, confirmation, détection précoce, score.
///
/// Entrées : interface, palette de la vue, dernier signal de la paire et ses réglages résolus.
/// Sortie : aucune.
fn afficher_indicateurs(
    ui: &mut egui::Ui,
    p: &Palette,
    signal: &SignalVisuel,
    strat: &ConfigurationStrategie,
) {
    let ok = p.calme;
    let eteint = p.texte_faible;

    // Niveau d'alerte
    ui.label(
        egui::RichText::new(texte_niveau(signal))
            .strong()
            .size(15.0)
            .color(p.niveau(signal.niveau, signal.direction_alerte)),
    )
    .on_hover_text(AIDE_NIVEAUX);

    // Sources
    let sources = if signal.synthetique {
        "🧮 Paire calculée (quotient de deux paires en euros)".to_string()
    } else if signal.sources.len() == 1 {
        format!("📡 Source unique : {}", signal.sources[0])
    } else if signal.sources.is_empty() {
        "📡 Sources : —".to_string()
    } else {
        format!("📡 Sources : {}", signal.sources.join(", "))
    };
    ui.label(egui::RichText::new(sources).small().color(p.texte_faible))
        .on_hover_text(
            "Plateformes dont les bougies sont agrégées pour cette paire.\n\
             Une paire calculée est obtenue bougie par bougie à partir de deux paires réelles \
             (approximation : pas de volume, mèches estimées).",
        );

    ui.add_space(4.0);
    ui.label(egui::RichText::new("Confirmation").strong())
        .on_hover_text(
            "Indicateurs lents qui valident un retournement déjà engagé (niveau 🔴 / 🔵).",
        );

    // Tendance confirmée
    let confirmee = match signal.tendance_confirmee {
        Some(d) => format!("{} {}", fleche(d), d.libelle()),
        None => "—".to_string(),
    };
    ui.label(
        egui::RichText::new(format!("Tendance confirmée : {confirmee}"))
            .color(p.direction(signal.tendance_confirmee)),
    )
    .on_hover_text(AIDE_TENDANCE_CONFIRMEE);

    // Tendance EMA / Supertrend
    let couleur_tendance = p.tendance(signal.tendance);
    let f = &strat.filtre_macro;
    let aide_tendance = format!(
        "{AIDE_EMA}\n\nRéglage : EMA {}{}.",
        f.periode_ema,
        if f.utiliser_supertrend {
            format!(
                ", confirmée par le Supertrend (ATR {} × {})\n\n{AIDE_SUPERTREND}",
                f.periode_supertrend, f.multiplicateur_supertrend
            )
        } else {
            " (Supertrend désactivé)".to_string()
        }
    );
    ui.label(
        egui::RichText::new(format!(
            "Tendance EMA{} : {}",
            if f.utiliser_supertrend {
                " + Supertrend"
            } else {
                ""
            },
            signal.tendance.libelle()
        ))
        .color(couleur_tendance),
    )
    .on_hover_text(aide_tendance);

    // ADX, DI+/DI− et pente
    let mode = strat.detection.adx_mode;
    let aide_adx = format!(
        "{AIDE_ADX}\n\nDI+ / DI− : lignes directionnelles positive et négative ; \
         la plus haute indique le sens dominant.\n↗ / ↘ : pente de l'ADX sur 3 bougies.\n\n\
         {AIDE_MODE_ADX}\n\nRéglage : période {}, seuil {:.0}, critère « {} ».",
        strat.adx.periode,
        strat.adx.seuil_minimal,
        mode.libelle()
    );
    let pente = if signal.adx_en_hausse { "↗" } else { "↘" };
    let di = match (signal.di_plus, signal.di_moins) {
        (Some(p), Some(m)) => format!("  DI+ {p:.0} / DI− {m:.0}"),
        _ => String::new(),
    };
    ligne_indicateur(
        ui,
        format!("ADX : {:.1} {pente}{di}", signal.adx),
        Some(if signal.adx_valide {
            ("✔ OK", ok)
        } else {
            ("✖ FAIBLE", eteint)
        }),
        &aide_adx,
    );

    // Volume
    let aide_volume = format!(
        "{AIDE_VOLUME}\n\nRéglage : SMA {} bougies, cassure à {:.2}×, critère {}.",
        strat.volume.periode_moyenne_mobile,
        strat.volume.multiplicateur,
        if strat.volume.actif {
            "exigé"
        } else {
            "ignoré"
        }
    );
    if signal.synthetique {
        ligne_indicateur(
            ui,
            "Volume : n/a".to_string(),
            Some(("paire calculée", eteint)),
            &aide_volume,
        );
    } else {
        ligne_indicateur(
            ui,
            format!("Volume : {:.2}×", signal.ratio_volume),
            Some(if !strat.volume.actif {
                ("non exigé", eteint)
            } else if signal.volume_valide {
                ("✔ CASSURE", ok)
            } else {
                ("✖ NORMAL", eteint)
            }),
            &aide_volume,
        );
    }

    // Détection précoce
    ui.add_space(4.0);
    let det = &strat.detection;
    ui.label(egui::RichText::new("Détection précoce").strong())
        .on_hover_text(format!(
            "{AIDE_SIGNAUX_PRECOCES}\n\n{AIDE_MIN_SIGNAUX}\nRéglage : {} signal(s).",
            det.min_signaux_precoces
        ));
    let rsi = match signal.rsi {
        Some(r) => format!("RSI : {r:.1}"),
        None => "RSI : —".to_string(),
    };
    let zone_rsi = match signal.rsi {
        Some(r) if r >= 70.0 => Some(("suracheté", p.baisse)),
        Some(r) if r <= 30.0 => Some(("survendu", p.hausse)),
        _ => None,
    };
    ligne_indicateur(
        ui,
        rsi,
        zone_rsi,
        &format!("{AIDE_RSI}\n\nRéglage : période {}.", det.periode_rsi),
    );
    if !det.actifs {
        ui.label(egui::RichText::new("Signaux précoces désactivés").color(eteint))
            .on_hover_text(AIDE_SIGNAUX_PRECOCES);
    } else {
        for type_signal in SignalPrecoce::TOUS {
            let actif = signal
                .signaux_detection
                .iter()
                .find(|s| s.signal == type_signal);
            let (etat, couleur) = match actif {
                Some(s) => (
                    format!("{} {}", fleche(s.direction), s.direction.libelle()),
                    p.direction(Some(s.direction)),
                ),
                None => ("—".to_string(), eteint),
            };
            ligne_indicateur(
                ui,
                format!("{} :", type_signal.libelle()),
                Some((&etat, couleur)),
                &aide_signal(type_signal, det),
            );
        }
    }

    // Score de confirmation
    ui.add_space(6.0);
    ui.label(format!("Score : {}/100", signal.score))
        .on_hover_text(AIDE_SCORE);
    let couleur_barre = if signal.score >= strat.score_min_alerte.min(100) as u8 {
        p.calme
    } else if signal.score >= 50 {
        p.vigilance
    } else {
        p.texte_faible
    };
    ui.add(
        egui::ProgressBar::new(signal.score as f32 / 100.0)
            .fill(couleur_barre)
            .animate(signal.est_alerte),
    )
    .on_hover_text(AIDE_SCORE);
}

/// Disposition des champs de réglage.
#[derive(Clone, Copy, PartialEq)]
enum Disposition {
    /// Libellé puis contrôle, l'un sous l'autre (carte d'une paire).
    Verticale,
    /// Une ligne par champ (barre étroite).
    Lignes,
    /// Champs à la suite (barre large, déjà dans un `horizontal_wrapped`).
    EnLigne,
}

/// Affiche un champ de réglage avec sa bulle d'aide.
///
/// Entrées : interface, disposition, libellé, description affichée au survol et contrôle.
/// Sortie : aucune ; le contrôle modifie directement sa valeur.
fn champ(
    ui: &mut egui::Ui,
    disposition: Disposition,
    libelle: &str,
    aide: &str,
    controle: impl FnOnce(&mut egui::Ui) -> egui::Response,
) {
    let corps = |ui: &mut egui::Ui| {
        ui.label(libelle).on_hover_text(aide);
        controle(ui).on_hover_text(aide);
    };
    if disposition == Disposition::Lignes {
        ui.horizontal(corps);
    } else {
        corps(ui);
    }
}

/// Séparateur entre groupes de champs, seulement en disposition en ligne.
fn separer(ui: &mut egui::Ui, disposition: Disposition) {
    if disposition == Disposition::EnLigne {
        ui.separator();
    } else {
        ui.add_space(4.0);
    }
}

/// Champs d'édition des indicateurs d'un paramétrage (utilisés par la barre et par chaque carte).
///
/// Entrées : interface egui, stratégie modifiable et choix de disposition.
/// Sortie : affiche les contrôles et met à jour directement la stratégie.
fn editeur_indicateurs(
    ui: &mut egui::Ui,
    s: &mut ConfigurationStrategie,
    disposition_verticale: bool,
) {
    let d = if disposition_verticale {
        Disposition::Verticale
    } else if ui.available_width() < 500.0 {
        Disposition::Lignes
    } else {
        Disposition::EnLigne
    };

    champ(
        ui,
        d,
        "Période",
        "Durée d'une bougie analysée (1d = une bougie par jour).",
        |ui| {
            egui::ComboBox::from_id_salt(ui.id().with("unite_temps"))
                .selected_text(s.unite_temps.as_str())
                .width(60.0)
                .show_ui(ui, |ui| {
                    for u in UNITES_TEMPS {
                        ui.selectable_value(&mut s.unite_temps, u.to_string(), *u);
                    }
                })
                .response
        },
    );
    separer(ui, d);

    // Confirmation
    champ(ui, d, "EMA période", AIDE_EMA, |ui| {
        ui.add(egui::DragValue::new(&mut s.filtre_macro.periode_ema).range(2..=1000))
    });
    ui.checkbox(&mut s.filtre_macro.utiliser_supertrend, "Supertrend")
        .on_hover_text(AIDE_SUPERTREND);
    ui.add_enabled_ui(s.filtre_macro.utiliser_supertrend, |ui| {
        let f = &mut s.filtre_macro;
        champ(ui, d, "ATR période", AIDE_SUPERTREND, |ui| {
            ui.add(egui::DragValue::new(&mut f.periode_supertrend).range(1..=100))
        });
        champ(ui, d, "Supertrend ×", AIDE_SUPERTREND, |ui| {
            ui.add(
                egui::DragValue::new(&mut f.multiplicateur_supertrend)
                    .range(0.1..=10.0)
                    .speed(0.05),
            )
        });
    });
    separer(ui, d);
    champ(ui, d, "ADX période", AIDE_ADX, |ui| {
        ui.add(egui::DragValue::new(&mut s.adx.periode).range(2..=100))
    });
    champ(ui, d, "ADX seuil", AIDE_ADX, |ui| {
        ui.add(
            egui::DragValue::new(&mut s.adx.seuil_minimal)
                .range(1.0..=100.0)
                .speed(0.5),
        )
    });
    champ(ui, d, "Critère ADX", AIDE_MODE_ADX, |ui| {
        egui::ComboBox::from_id_salt(ui.id().with("adx_mode"))
            .selected_text(s.detection.adx_mode.libelle())
            .width(80.0)
            .show_ui(ui, |ui| {
                for mode in ModeAdx::TOUS {
                    ui.selectable_value(&mut s.detection.adx_mode, mode, mode.libelle());
                }
            })
            .response
    });
    separer(ui, d);
    ui.checkbox(&mut s.volume.actif, "Volume")
        .on_hover_text(AIDE_VOLUME);
    ui.add_enabled_ui(s.volume.actif, |ui| {
        let v = &mut s.volume;
        champ(ui, d, "Volume SMA (bougies)", AIDE_VOLUME, |ui| {
            ui.add(egui::DragValue::new(&mut v.periode_moyenne_mobile).range(2..=500))
        });
        champ(ui, d, "Multiplicateur volume", AIDE_VOLUME, |ui| {
            ui.add(
                egui::DragValue::new(&mut v.multiplicateur)
                    .range(0.1..=10.0)
                    .speed(0.05)
                    .suffix("×"),
            )
        });
    });
    separer(ui, d);

    // Détection précoce
    let det = &mut s.detection;
    ui.checkbox(&mut det.actifs, "Signaux précoces")
        .on_hover_text(AIDE_SIGNAUX_PRECOCES);
    ui.add_enabled_ui(det.actifs, |ui| {
        champ(ui, d, "RSI période", AIDE_RSI, |ui| {
            ui.add(egui::DragValue::new(&mut det.periode_rsi).range(2..=100))
        });
        champ(ui, d, "Pivot (bougies)", AIDE_PIVOT, |ui| {
            ui.add(egui::DragValue::new(&mut det.fenetre_pivot).range(1..=50))
        });
        champ(ui, d, "Écart période", AIDE_ECART, |ui| {
            ui.add(egui::DragValue::new(&mut det.periode_ecart).range(2..=200))
        });
        champ(ui, d, "Écart × ATR", AIDE_ECART, |ui| {
            ui.add(
                egui::DragValue::new(&mut det.multiplicateur_ecart)
                    .range(0.1..=20.0)
                    .speed(0.05),
            )
        });
        champ(ui, d, "Validité (bougies)", AIDE_VALIDITE, |ui| {
            ui.add(egui::DragValue::new(&mut det.validite).range(1..=200))
        });
        champ(ui, d, "Signaux pour vigilance", AIDE_MIN_SIGNAUX, |ui| {
            ui.add(
                egui::DragValue::new(&mut det.min_signaux_precoces)
                    .range(1..=NOMBRE_SIGNAUX_PRECOCES),
            )
        });
    });
}

/// Formate l'occupation du serveur pour l'en-tête (ex. « 🖥 Serveur : CPU 1.2 % · RAM 48 Mo (0.3 %) »).
fn texte_ressources(r: &RessourcesServeur) -> String {
    let memoire_mo = r.memoire_octets as f64 / (1024.0 * 1024.0);
    let memoire = if memoire_mo >= 1024.0 {
        format!("{:.2} Go", memoire_mo / 1024.0)
    } else {
        format!("{memoire_mo:.0} Mo")
    };
    let part = if r.memoire_totale_octets > 0 {
        format!(
            " ({:.1} %)",
            r.memoire_octets as f64 * 100.0 / r.memoire_totale_octets as f64
        )
    } else {
        String::new()
    };
    format!(
        "🖥 Serveur : CPU {:.1} % · RAM {memoire}{part}",
        r.cpu_pourcent
    )
}

impl eframe::App for ApplicationCryptobot {
    /// Dessine l'interface et traite les signaux, statuts et interactions utilisateur.
    ///
    /// Entrées : interface egui et frame courant.
    /// Sortie : met à jour l'état de l'application et dessine la frame; ne retourne pas de valeur.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // 1. Réception des états et réponses du moteur
        self.recevoir();

        if let Some(erreur) = self.erreur_dialogue.clone() {
            let mut fermer = false;
            egui::Window::new("Erreur de source de données")
                .collapsible(false)
                .resizable(true)
                .default_width(520.0)
                .show(&ctx, |ui| {
                    ui.label(erreur);
                    if ui.button("Fermer").clicked() {
                        fermer = true;
                    }
                });
            if fermer {
                self.erreur_dialogue = None;
            }
        }

        // Le thread réseau réveille l'IHM à chaque retour ; ce délai fait avancer l'âge affiché.
        ctx.request_repaint_after(std::time::Duration::from_secs(1));

        // Vue : palette, fenêtre de départ, et vue Mini qui remplace toute l'interface.
        if self.theme_applique != Some(self.vue) {
            self.vue.palette().appliquer(&ctx);
            self.theme_applique = Some(self.vue);
        }
        if self.fenetre_a_regler {
            self.fenetre_a_regler = false;
            if self.vue == Vue::Mini {
                self.regler_fenetre(&ctx, true);
            }
        }
        let p = self.vue.palette();
        if self.vue == Vue::Mini {
            let en_direct = self.flux_vivant();
            let action = egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(p.fond).inner_margin(14))
                .show(ui, |ui| {
                    let donnees = DonneesVue {
                        palette: &p,
                        paires: &self.paires,
                        parametrages: &self.parametrages,
                        choisie: self.paire_choisie.as_deref(),
                        historique: &self.historique_prix,
                    };
                    vues::mini(ui, &donnees, en_direct)
                })
                .inner;
            if let Some(ActionVue::Agrandir(paire)) = action {
                if paire.is_some() {
                    self.paire_choisie = paire;
                }
                self.changer_de_vue(&ctx, self.vue_precedente);
            }
            return;
        }
        let mut nouvelle_vue: Option<Vue> = None;

        let mode_avant = self.mode_actif;
        let mut parcourir: Option<String> = None;
        let mut lancer_test = false;
        let mut fournisseurs_modifies = false;

        // 2. EN-TÊTE : vue, moteur, mode, flux, Telegram, réglages
        egui::Panel::top("en_tete")
            .frame(
                egui::Frame::new()
                    .fill(p.fond)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| {
                // Le choix de la vue et du moteur reste actif même quand le moteur ne répond pas.
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Predict")
                            .strong()
                            .size(19.0)
                            .color(p.texte),
                    );
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(p.surface)
                        .corner_radius(8.0)
                        .inner_margin(3)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for v in Vue::TOUTES {
                                    let choisie = v == self.vue;
                                    let bouton = egui::Button::new(
                                        egui::RichText::new(v.libelle()).color(if choisie {
                                            p.texte
                                        } else {
                                            p.texte_doux
                                        }),
                                    )
                                    .fill(if choisie {
                                        p.surface_forte
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    })
                                    .stroke(egui::Stroke::NONE);
                                    if ui.add(bouton).on_hover_text(v.aide()).clicked() {
                                        nouvelle_vue = Some(v);
                                    }
                                }
                            });
                        });
                    ui.add_space(6.0);
                    self.menu_serveur(ui);
                    if let Some(r) = self.ressources {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(texte_ressources(&r))
                                    .small()
                                    .color(p.texte_faible),
                            )
                            .on_hover_text(
                                "Occupation du processus serveur (mise à jour toutes les 2 s)",
                            );
                        });
                    }
                });
                // Commandes grisées tant que le moteur ne répond pas.
                if !self.connecte {
                    ui.disable();
                }
                ui.horizontal_wrapped(|ui| {
                    if matches!(
                        self.mode_actif,
                        ModeExecution::TempsReel | ModeExecution::Simulation
                    ) {
                        let (couleur, texte) = match self.dernier_message {
                            None => (p.texte_faible, "En attente de messages".to_string()),
                            Some(t) => {
                                let age = t.elapsed().as_secs();
                                let couleur = match age {
                                    0..=9 => p.calme,
                                    10..=59 => p.vigilance,
                                    _ => p.baisse,
                                };
                                (
                                    couleur,
                                    format!("{} msg · dernier il y a {} s", self.nb_messages, age),
                                )
                            }
                        };
                        vues::point(ui, couleur);
                        ui.label(egui::RichText::new(texte).color(p.texte_doux))
                            .on_hover_text("Messages reçus du flux en direct depuis le lancement");
                        ui.separator();
                    }

                    egui::ComboBox::from_id_salt("mode")
                        .selected_text(match self.mode_actif {
                            ModeExecution::TempsReel => "Temps réel (multi-sources)",
                            ModeExecution::Simulation => "Simulation locale",
                            ModeExecution::BacktestPeriode => "Test historique (REST)",
                            ModeExecution::BacktestFichier => "Fichier local (JSON)",
                        })
                        .show_ui(ui, |ui| {
                            for (mode, libelle) in [
                                (ModeExecution::TempsReel, "Temps réel (multi-sources)"),
                                (ModeExecution::Simulation, "Simulation locale"),
                                (ModeExecution::BacktestPeriode, "Test historique (REST)"),
                                (ModeExecution::BacktestFichier, "Fichier local (JSON)"),
                            ] {
                                ui.selectable_value(&mut self.mode_actif, mode, libelle);
                            }
                        })
                        .response
                        .on_hover_text("Mode d'analyse du moteur");

                    if self.mode_actif == ModeExecution::TempsReel {
                        ui.menu_button("📡 Flux", |ui| {
                            ui.label(
                                egui::RichText::new("Plateformes interrogées")
                                    .small()
                                    .color(p.texte_faible),
                            );
                            for (fournisseur, libelle) in [
                                (Fournisseur::Binance, "Binance"),
                                (Fournisseur::Kraken, "Kraken"),
                                (Fournisseur::Coinbase, "Coinbase"),
                            ] {
                                let mut actif = self.fournisseurs.contains(&fournisseur);
                                if ui
                                    .add_enabled(
                                        !actif || self.fournisseurs.len() > 1,
                                        egui::Checkbox::new(&mut actif, libelle),
                                    )
                                    .changed()
                                {
                                    if actif {
                                        if !self.fournisseurs.contains(&fournisseur) {
                                            self.fournisseurs.push(fournisseur);
                                        }
                                    } else {
                                        self.fournisseurs.retain(|f| *f != fournisseur);
                                    }
                                    fournisseurs_modifies = true;
                                }
                            }
                        })
                        .response
                        .on_hover_text("Plateformes dont les bougies sont agrégées");
                    }
                    self.menu_notifications(ui);
                    ui.toggle_value(&mut self.reglages_ouverts, "⚙ Réglages")
                        .on_hover_text(
                            "Affiche les réglages des indicateurs (défaut ou par paire)",
                        );
                });

                // Barre de sous-menu dynamique pour le Backtest / Test
                if self.mode_actif == ModeExecution::BacktestPeriode
                    || self.mode_actif == ModeExecution::BacktestFichier
                {
                    ui.separator();
                    ui.vertical(|ui| {
                        if self.mode_actif == ModeExecution::BacktestPeriode {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Début (AAAA-MM-JJ) :");
                                ui.text_edit_singleline(&mut self.date_debut);
                                if ui
                                    .button("📅")
                                    .on_hover_text("Choisir la date de début")
                                    .clicked()
                                {
                                    if let Ok(date) =
                                        NaiveDate::parse_from_str(&self.date_debut, "%Y-%m-%d")
                                    {
                                        self.date_debut_mois =
                                            NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
                                                .unwrap();
                                    }
                                    self.calendrier_debut_ouvert = true;
                                }
                                ui.label("Fin (AAAA-MM-JJ) :");
                                ui.text_edit_singleline(&mut self.date_fin);
                                if ui
                                    .button("📅")
                                    .on_hover_text("Choisir la date de fin")
                                    .clicked()
                                {
                                    if let Ok(date) =
                                        NaiveDate::parse_from_str(&self.date_fin, "%Y-%m-%d")
                                    {
                                        self.date_fin_mois =
                                            NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
                                                .unwrap();
                                    }
                                    self.calendrier_fin_ouvert = true;
                                }
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Chemin fichier test :");
                                ui.text_edit_singleline(&mut self.chemin_fichier_test);
                                if ui
                                    .button("📂 Parcourir...")
                                    .on_hover_text("Fichiers de la machine du moteur")
                                    .clicked()
                                {
                                    parcourir = Some(dossier_de(&self.chemin_fichier_test));
                                }
                            });
                        }

                        ui.label("Paires à jouer :");
                        let mut selection = self.symboles_test.clone();
                        ui.horizontal_wrapped(|ui| {
                            for symbole in &self.symboles_test_disponibles {
                                let mut coche = selection.contains(&symbole.to_uppercase());
                                if ui.checkbox(&mut coche, formater_paire(symbole)).changed() {
                                    if coche {
                                        selection.insert(symbole.to_uppercase());
                                    } else {
                                        selection.remove(&symbole.to_uppercase());
                                    }
                                }
                            }
                        });
                        self.symboles_test = selection;

                        if ui.button("▶ Charger & Lancer l'Analyse").clicked() {
                            lancer_test = true;
                        }
                    });
                }

                if self.reglages_ouverts {
                    // Paramètres de calcul : appliqués par « Appliquer » (relance le mode courant)
                    ui.separator();
                    let mut actions: Vec<ActionReglages> = Vec::new();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Réglages :");
                        egui::ComboBox::from_id_salt("portee")
                            .selected_text(libelle_portee(&self.portee))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.portee, Portee::Generique, "Défaut")
                                    .on_hover_text("S'applique aux paires sans réglage propre");
                                for symbole in &self.symboles_test_disponibles {
                                    let propre = self.parametrages.paires.contains_key(symbole);
                                    let texte = if propre {
                                        format!("{symbole} ★")
                                    } else {
                                        symbole.clone()
                                    };
                                    ui.selectable_value(
                                        &mut self.portee,
                                        Portee::Paire(symbole.clone()),
                                        texte,
                                    );
                                }
                            });
                        if matches!(self.portee, Portee::Paire(_)) {
                            let propre = self.parametrages.a_un_reglage_propre(&self.portee);
                            ui.label(if propre {
                                "(réglage propre ★)"
                            } else {
                                "(suit le défaut)"
                            });
                            if ui
                                .add_enabled(propre, egui::Button::new("↺ Revenir au défaut"))
                                .clicked()
                            {
                                actions.push(ActionReglages::RevenirAuDefaut(self.portee.clone()));
                            }
                        }
                        ui.separator();
                        if ui
                            .button("📋 Copier")
                            .on_hover_text("Copie ces réglages pour les coller sur une autre paire")
                            .clicked()
                        {
                            actions.push(ActionReglages::Copier(self.portee.clone()));
                        }
                        let collage_possible = self.presse_papiers.is_some();
                        let texte_coller = match &self.presse_papiers {
                            Some((source, _)) => format!("📥 Coller « {source} »"),
                            None => "📥 Coller".to_string(),
                        };
                        if ui
                            .add_enabled(collage_possible, egui::Button::new(texte_coller))
                            .clicked()
                        {
                            actions.push(ActionReglages::Coller(self.portee.clone()));
                        }
                        if ui
                            .button("⇉ Copier vers…")
                            .on_hover_text("Copie ces réglages vers plusieurs paires")
                            .clicked()
                        {
                            self.copie_vers = Some(HashSet::new());
                        }
                        ui.separator();
                        let non_sauvegarde = self.parametrages != self.parametrages_sauvegardes;
                        if ui
                            .button(if non_sauvegarde {
                                "💾 Sauvegarder *"
                            } else {
                                "💾 Sauvegarder"
                            })
                            .on_hover_text(
                                "Écrit les réglages dans parametres.toml (rechargés au démarrage)",
                            )
                            .clicked()
                        {
                            actions.push(ActionReglages::Sauvegarder);
                        }
                        if non_sauvegarde {
                            ui.label(
                                egui::RichText::new("● modifications non sauvegardées")
                                    .color(egui::Color32::from_rgb(200, 120, 0)),
                            );
                        } else if !self.message_reglages.is_empty() {
                            ui.label(
                                egui::RichText::new(&self.message_reglages)
                                    .color(egui::Color32::GRAY),
                            );
                        }
                    });

                    let mut s = self.parametrages.lire(&self.portee);
                    let avant = s.clone();
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::Slider::new(&mut s.score_min_alerte, 0..=100)
                                .text("Seuil d'alerte"),
                        );
                        ui.separator();
                        editeur_indicateurs(ui, &mut s, false);
                        ui.separator();
                        if ui
                            .button("✔ Appliquer")
                            .on_hover_text("Relance l'analyse avec ces réglages")
                            .clicked()
                        {
                            lancer_test = true;
                        }
                    });
                    if s != avant {
                        self.parametrages.ecrire(&self.portee, s);
                    }
                    for action in actions {
                        self.executer_action_reglages(action);
                    }
                }
            });

        // Fenêtre « Copier vers… » : choix des paires qui reçoivent les réglages de la portée éditée.
        if let Some(mut cibles) = self.copie_vers.take() {
            let mut ouverte = true;
            let mut valider = false;
            let source = self.portee.clone();
            egui::Window::new(format!("Copier « {} » vers…", libelle_portee(&source)))
                .id(egui::Id::new("copie_vers"))
                .open(&mut ouverte)
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.small_button("Tout cocher").clicked() {
                            cibles.extend(self.symboles_test_disponibles.iter().cloned());
                        }
                        if ui.small_button("Aucune").clicked() {
                            cibles.clear();
                        }
                    });
                    for symbole in &self.symboles_test_disponibles {
                        if source == Portee::Paire(symbole.clone()) {
                            continue;
                        }
                        let mut coche = cibles.contains(symbole);
                        if ui.checkbox(&mut coche, formater_paire(symbole)).changed() {
                            if coche {
                                cibles.insert(symbole.clone());
                            } else {
                                cibles.remove(symbole);
                            }
                        }
                    }
                    ui.separator();
                    if ui
                        .add_enabled(!cibles.is_empty(), egui::Button::new("⇉ Copier"))
                        .clicked()
                    {
                        valider = true;
                    }
                });
            if valider {
                let mut liste: Vec<String> = cibles.into_iter().collect();
                liste.sort_unstable();
                self.executer_action_reglages(ActionReglages::CopierVers(source, liste));
            } else if ouverte {
                self.copie_vers = Some(cibles);
            }
        }

        if let Some(chemin) = parcourir {
            self.parcourir(chemin);
        }
        self.afficher_navigateur(&ctx);

        afficher_calendrier(
            &ctx,
            "Choisir la date de début",
            "calendrier_debut",
            &mut self.calendrier_debut_ouvert,
            &mut self.date_debut_mois,
            &mut self.date_debut,
        );
        afficher_calendrier(
            &ctx,
            "Choisir la date de fin",
            "calendrier_fin",
            &mut self.calendrier_fin_ouvert,
            &mut self.date_fin_mois,
            &mut self.date_fin,
        );

        if self.mode_actif != mode_avant {
            self.changer_de_mode();
        } else if fournisseurs_modifies {
            self.reinitialiser();
            self.statut = "Redémarrage avec les flux sélectionnés...".to_string();
            self.lancer();
        } else if lancer_test {
            if self.symboles_test.is_empty() {
                self.statut = "Sélectionnez au moins une paire à jouer.".to_string();
            } else {
                self.reinitialiser();
                self.statut = "Chargement en cours...".to_string();
                self.lancer();
            }
        }

        // 3. PANNEAU INFÉRIEUR : Journal des alertes
        let mut alerte_cliquee: Option<SignalVisuel> = None;
        egui::Panel::bottom("journal_alertes")
            .resizable(true)
            .default_size(150.0)
            .frame(
                egui::Frame::new()
                    .fill(p.fond)
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .stroke(egui::Stroke::new(1.0, p.bordure)),
            )
            .show(ui, |ui| {
                let affichees = self
                    .journal_alertes
                    .iter()
                    .filter(|a| self.filtre_alertes.retient(a))
                    .count();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Dernières alertes")
                            .strong()
                            .size(14.0)
                            .color(p.texte),
                    )
                    .on_hover_text(
                        "Alertes de niveau et de score. Cliquez une alerte pour afficher ses \
                         données dans le détail de sa paire.",
                    );
                    ui.label(
                        egui::RichText::new(if self.filtre_alertes.complet() {
                            format!("{}", self.journal_alertes.len())
                        } else {
                            format!("{affichees} / {}", self.journal_alertes.len())
                        })
                        .color(p.texte_faible),
                    );
                    ui.add_space(8.0);
                    let titre_filtre = if self.filtre_alertes.complet() {
                        "⏷ Types : tous"
                    } else {
                        "⏷ Types : filtrés"
                    };
                    let mut filtre_change = false;
                    ui.menu_button(titre_filtre, |ui| {
                        for categorie in CategorieAlerte::TOUTES {
                            let mut affichee = self.filtre_alertes.affiche(categorie);
                            if ui.checkbox(&mut affichee, categorie.libelle()).changed() {
                                self.filtre_alertes.regler(categorie, affichee);
                                filtre_change = true;
                            }
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Tout").clicked() {
                                self.filtre_alertes.tout_afficher();
                                filtre_change = true;
                            }
                            if ui.button("Rien").clicked() {
                                self.filtre_alertes.tout_masquer();
                                filtre_change = true;
                            }
                        });
                    })
                    .response
                    .on_hover_text(
                        "Choisir les types d'alerte affichés (et copiés) dans le journal.",
                    );
                    if filtre_change {
                        self.filtre_alertes.enregistrer();
                    }
                    let copie_recente = self
                        .journal_copie
                        .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2));
                    let libelle_copie = if copie_recente {
                        "✔ Copié"
                    } else {
                        "📋 Copier"
                    };
                    if ui
                        .add_enabled(affichees > 0, egui::Button::new(libelle_copie))
                        .on_hover_text(
                            "Copier les alertes affichées dans le presse-papiers, une par ligne \
                             (colonnes séparées par des tabulations, collables dans un tableur).",
                        )
                        .clicked()
                    {
                        ui.ctx().copy_text(filtre::texte_a_copier(
                            &self.journal_alertes,
                            &self.filtre_alertes,
                        ));
                        self.journal_copie = Some(Instant::now());
                    }
                    if copie_recente {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(500));
                    }
                });
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.journal_alertes.is_empty() {
                            ui.label(
                                egui::RichText::new("Aucune alerte pour le moment.")
                                    .color(p.texte_faible),
                            );
                        } else if !self
                            .journal_alertes
                            .iter()
                            .any(|a| self.filtre_alertes.retient(a))
                        {
                            ui.label(
                                egui::RichText::new(
                                    "Aucune alerte des types choisis (menu « Types »).",
                                )
                                .color(p.texte_faible),
                            );
                        }
                        for (index, alerte) in self
                            .journal_alertes
                            .iter()
                            .enumerate()
                            .filter(|(_, a)| self.filtre_alertes.retient(a))
                        {
                            let selectionnee = self.selection.as_ref().is_some_and(|s| {
                                s.symbole == alerte.symbole && s.horodatage == alerte.horodatage
                            });
                            let ligne = egui::Frame::new()
                                .fill(if selectionnee {
                                    p.surface_forte
                                } else {
                                    egui::Color32::TRANSPARENT
                                })
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(&alerte.horodatage)
                                                .monospace()
                                                .size(12.0)
                                                .color(p.texte_faible),
                                        );
                                        ui.label(
                                            egui::RichText::new(formater_paire(&alerte.symbole))
                                                .strong()
                                                .color(p.texte),
                                        );
                                        ui.label(egui::RichText::new(texte_niveau(alerte)).color(
                                            p.niveau(alerte.niveau, alerte.direction_alerte),
                                        ))
                                        .on_hover_text(AIDE_NIVEAUX);
                                        let signaux: Vec<_> = alerte
                                            .signaux_detection
                                            .iter()
                                            .map(|s| {
                                                format!(
                                                    "{} {}",
                                                    fleche(s.direction),
                                                    s.signal.libelle()
                                                )
                                            })
                                            .collect();
                                        if !signaux.is_empty() {
                                            ui.label(
                                                egui::RichText::new(signaux.join(", "))
                                                    .color(p.texte_doux),
                                            );
                                        }
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} · {} · ADX {:.1} · score {}/100",
                                                formater_prix(alerte.prix),
                                                alerte.tendance.libelle(),
                                                alerte.adx,
                                                alerte.score
                                            ))
                                            .color(p.texte_faible),
                                        );
                                    });
                                });
                            let reponse = ui
                                .interact(
                                    ligne.response.rect,
                                    ui.id().with(("alerte", index)),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if reponse.clicked() {
                                alerte_cliquee = Some(alerte.clone());
                            }
                        }
                    });
            });
        if let Some(alerte) = alerte_cliquee {
            self.paire_choisie = Some(alerte.symbole.clone());
            self.selection = Some(alerte);
        }

        // 4. PANNEAU DE DÉTAIL : tous les indicateurs et les réglages de la paire choisie.
        // Toujours ouvert dans le Cockpit ; ouvert par un clic dans les Cartes et la Matrice.
        let detail = self
            .paire_choisie
            .clone()
            .filter(|s| self.paires.contains_key(s))
            .or_else(|| {
                (self.vue == Vue::Cockpit)
                    .then(|| self.paires.keys().next().cloned())
                    .flatten()
            });
        let mut retour_direct = false;
        let mut appliquer = false;
        let mut fermer_detail = false;
        let mut modification: Option<(String, ConfigurationStrategie)> = None;
        let mut actions: Vec<ActionReglages> = Vec::new();
        if let Some(symbole) = detail {
            let presse_papiers = self
                .presse_papiers
                .as_ref()
                .map(|(source, _)| source.clone());
            egui::Panel::right("detail_paire")
                .resizable(true)
                .default_size(340.0)
                .frame(
                    egui::Frame::new()
                        .fill(if p.sombre { p.fond } else { p.surface })
                        .inner_margin(egui::Margin::symmetric(18, 14))
                        .stroke(egui::Stroke::new(1.0, p.bordure)),
                )
                .show(ui, |ui| {
                    let alerte_affichee = self.selection.as_ref().filter(|s| s.symbole == symbole);
                    let signal = alerte_affichee.unwrap_or(&self.paires[&symbole]);
                    let mut strat = self.parametrages.resoudre(&symbole).clone();
                    let strat_initiale = strat.clone();
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {}",
                                formater_paire(&symbole),
                                signal.unite
                            ))
                            .color(p.texte_doux),
                        );
                        if self.vue != Vue::Cockpit {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Fermer").clicked() {
                                        fermer_detail = true;
                                    }
                                },
                            );
                        }
                    });
                    let couleur_prix = if signal.prix > signal.prix_precedent {
                        p.calme
                    } else if signal.prix < signal.prix_precedent {
                        p.baisse
                    } else {
                        p.texte
                    };
                    ui.label(
                        egui::RichText::new(formater_prix(signal.prix))
                            .monospace()
                            .size(26.0)
                            .color(couleur_prix),
                    );
                    if alerte_affichee.is_some() {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("Alerte du {}", signal.horodatage))
                                    .strong()
                                    .color(p.vigilance),
                            );
                            if ui
                                .small_button("↩ Direct")
                                .on_hover_text("Revenir aux données en direct")
                                .clicked()
                            {
                                retour_direct = true;
                            }
                        });
                    }
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            afficher_indicateurs(ui, &p, signal, &strat);
                            ui.add_space(8.0);
                            let portee = Portee::Paire(symbole.clone());
                            let propre = self.parametrages.a_un_reglage_propre(&portee);
                            egui::CollapsingHeader::new(if propre {
                                "⚙ Réglages de la paire ★"
                            } else {
                                "⚙ Réglages de la paire (défaut)"
                            })
                            .id_salt(("reglages_paire", &symbole))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .small_button("📋 Copier")
                                        .on_hover_text("Copie les réglages de cette paire")
                                        .clicked()
                                    {
                                        actions.push(ActionReglages::Copier(portee.clone()));
                                    }
                                    let texte = match &presse_papiers {
                                        Some(source) => format!("📥 Coller « {source} »"),
                                        None => "📥 Coller".to_string(),
                                    };
                                    if ui
                                        .add_enabled(
                                            presse_papiers.is_some(),
                                            egui::Button::new(texte).small(),
                                        )
                                        .clicked()
                                    {
                                        actions.push(ActionReglages::Coller(portee.clone()));
                                    }
                                    if ui
                                        .add_enabled(propre, egui::Button::new("↺ Défaut").small())
                                        .on_hover_text(
                                            "Supprime le réglage propre : la paire suit le défaut",
                                        )
                                        .clicked()
                                    {
                                        actions
                                            .push(ActionReglages::RevenirAuDefaut(portee.clone()));
                                    }
                                });
                                ui.add(
                                    egui::Slider::new(&mut strat.score_min_alerte, 0..=100)
                                        .text("Seuil"),
                                )
                                .on_hover_text(AIDE_SCORE);
                                editeur_indicateurs(ui, &mut strat, true);
                                if ui
                                    .button("✔ Appliquer")
                                    .on_hover_text("Relance l'analyse avec ces réglages")
                                    .clicked()
                                {
                                    appliquer = true;
                                }
                            });
                        });
                    if strat != strat_initiale {
                        modification = Some((symbole.clone(), strat));
                    }
                });
        }
        if let Some((symbole, strat)) = modification {
            self.parametrages.ecrire(&Portee::Paire(symbole), strat);
        }
        for action in actions {
            self.executer_action_reglages(action);
        }
        if appliquer {
            self.reinitialiser();
            self.statut = "Chargement en cours...".to_string();
            self.lancer();
        }
        if retour_direct {
            self.selection = None;
        }
        if fermer_detail {
            self.paire_choisie = None;
            self.selection = None;
        }

        // 5. PANNEAU CENTRAL : état de la connexion, vigilance générale et vue choisie.
        let action = egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.fond)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| {
                if let Some(erreur) = &self.erreur_reseau {
                    ui.label(
                        egui::RichText::new(format!("⚠ {erreur} — nouvelle tentative…"))
                            .strong()
                            .color(p.baisse),
                    );
                } else if self.instance.is_none() {
                    ui.label(egui::RichText::new("Connexion au moteur…").color(p.texte_faible));
                }
                if !self.statut.is_empty() {
                    ui.label(egui::RichText::new(&self.statut).color(p.vigilance));
                }
                if let Some(sens) = self.paires.values().find_map(|s| s.vigilance_generale) {
                    let couleur = match sens {
                        DirectionAlerte::Baisse => p.generale,
                        DirectionAlerte::Hausse => p.hausse,
                    };
                    egui::Frame::new()
                        .fill(p.teinte(couleur))
                        .stroke(egui::Stroke::new(1.0, couleur))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                egui::RichText::new(format!(
                                    "Vigilance générale : le marché bascule à la {}",
                                    sens.libelle()
                                ))
                                .strong()
                                .size(16.0)
                                .color(couleur),
                            )
                            .on_hover_text(
                                "Plusieurs paires d'exposition (en euros) sont en vigilance dans le \
                                 même sens, ou toutes les paires de rotation baissent face au BTC.\n\
                                 Le nombre de paires requis se règle dans config.toml \
                                 ([alertes] min_paires_diffusion).",
                            );
                        });
                }
                let donnees = DonneesVue {
                    palette: &p,
                    paires: &self.paires,
                    parametrages: &self.parametrages,
                    choisie: self.paire_choisie.as_deref(),
                    historique: &self.historique_prix,
                };
                match self.vue {
                    Vue::Cockpit => vues::cockpit(ui, &donnees),
                    Vue::Cartes => vues::cartes(ui, &donnees),
                    Vue::Matrice => vues::matrice(ui, &donnees),
                    Vue::Mini => None,
                }
            })
            .inner;
        if let Some(ActionVue::Choisir(symbole)) = action {
            if self
                .selection
                .as_ref()
                .is_some_and(|s| s.symbole != symbole)
            {
                self.selection = None;
            }
            self.paire_choisie = Some(symbole);
        }
        if let Some(vue) = nouvelle_vue {
            self.changer_de_vue(&ctx, vue);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formate_les_prix_selon_leur_ordre_de_grandeur() {
        assert_eq!(super::formater_prix(41111.94), "41 111.94");
        assert_eq!(super::formater_prix(51.46), "51.46");
        assert_eq!(super::formater_prix(3.5), "3.5000");
        assert_eq!(super::formater_prix(0.69), "0.69000");
        assert_eq!(super::formater_prix(0.031199), "0.031199");
        assert_eq!(super::formater_prix(0.0000168), "0.000016800");
        assert_eq!(super::formater_prix(0.0), "0.00");
    }
}
