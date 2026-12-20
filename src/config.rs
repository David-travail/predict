//! Parsing et validation de la configuration de l'application à partir de `config.toml`.

use crate::core::modeles::TypePaire;
use crate::data::sources::Fournisseur;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

/// Configuration racine de l'application, reflétant la structure de `config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigurationApplication {
    #[serde(rename = "pairs")]
    pub paires: ConfigurationPaires,
    #[serde(rename = "timeframes")]
    pub unites_temps: ConfigurationUnitesTemps,
    #[serde(rename = "strategy")]
    pub strategie: ConfigurationStrategie,
    #[serde(rename = "network")]
    pub reseau: ConfigurationReseau,
    #[serde(rename = "data_sources", default)]
    pub sources_donnees: ConfigurationSources,
    #[serde(rename = "telegram", default)]
    pub telegram: ConfigurationTelegram,
    #[serde(rename = "logs", default)]
    pub journaux: ConfigurationJournaux,
    #[serde(rename = "ui", default)]
    pub ihm: ConfigurationIhm,
    /// Réglages communs à toutes les paires pour les niveaux d'alerte (`[alertes]`).
    #[serde(default)]
    pub alertes: ConfigurationAlertes,
    /// Rapport de backtest : frais, jeux de réglages comparés, périodes (`[backtest]`).
    #[serde(default)]
    pub backtest: ConfigurationBacktest,
    /// Blocs de paires (`[groups.<nom>]`), chacun avec son paramétrage optionnel.
    #[serde(rename = "groups", default)]
    pub groupes: BTreeMap<String, ConfigurationGroupe>,
    /// Paramétrage propre à une paire (`[overrides.<SYMBOLE>]`).
    #[serde(rename = "overrides", default)]
    pub surcharges: BTreeMap<String, ConfigurationStrategie>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigurationTelegram {
    #[serde(rename = "bot_token")]
    pub jeton_bot: String,
    #[serde(rename = "chat_id")]
    pub identifiant_chat: String,
    /// Notifications envoyées (`[telegram.notifications]`), choisies depuis l'IHM.
    pub notifications: ChoixNotifications,
}

/// Types de notifications Telegram à envoyer (section `[telegram.notifications]`).
///
/// Absent du fichier : tout est envoyé, sauf les niveaux précoces (⚠️ vigilance et 🟠 vigilance
/// générale), que le backtest ne distingue pas du hasard : ils restent dans l'IHM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChoixNotifications {
    /// « Moteur démarré » à chaque lancement d'un mode.
    #[serde(rename = "engine_start")]
    pub demarrage: bool,
    /// « Moteur arrêté » à l'arrêt du processus.
    #[serde(rename = "engine_stop")]
    pub arret: bool,
    /// Connexion et déconnexion des IHM (mode `--serve`).
    #[serde(rename = "ui_connection")]
    pub presence_ihm: bool,
    /// 🔴 Retournement à la baisse confirmé, en temps réel.
    #[serde(rename = "trend_reversal")]
    pub retournements: bool,
    /// ⚠️ Vigilance (et 🔵 reprise possible) sur une paire : information, désactivée par défaut.
    #[serde(rename = "trend_warning")]
    pub vigilance: bool,
    /// 🟠 Vigilance générale : le marché entier bascule ; désactivée par défaut.
    #[serde(rename = "trend_warning_global")]
    pub vigilance_generale: bool,
    /// 🔵 Reprise confirmée : retournement à la hausse.
    #[serde(rename = "trend_recovery")]
    pub reprise: bool,
}

impl Default for ChoixNotifications {
    fn default() -> Self {
        Self {
            demarrage: true,
            arret: true,
            presence_ihm: true,
            retournements: true,
            vigilance: false,
            vigilance_generale: false,
            reprise: true,
        }
    }
}

impl ChoixNotifications {
    /// Enregistre le choix dans la section `[telegram.notifications]` d'un `config.toml`
    /// existant, sans toucher au reste du fichier (commentaires conservés).
    ///
    /// Entrée : chemin du fichier de configuration.
    /// Sortie : `Ok(())` après écriture atomique (fichier temporaire puis renommage), sinon
    /// une erreur de lecture, de parsing ou d'écriture.
    pub fn enregistrer(&self, chemin: &Path) -> Result<(), Box<dyn Error>> {
        let contenu = fs::read_to_string(chemin)
            .map_err(|erreur| format!("Impossible de lire '{}': {erreur}", chemin.display()))?;
        let nouveau = self.inserer_dans(&contenu).map_err(|erreur| {
            format!(
                "Erreur de parsing TOML dans '{}': {erreur}",
                chemin.display()
            )
        })?;
        let temporaire = chemin.with_extension("toml.tmp");
        fs::write(&temporaire, nouveau)?;
        fs::rename(&temporaire, chemin)?;
        Ok(())
    }

    /// Remplace le choix dans un contenu TOML.
    ///
    /// Entrée : contenu de `config.toml`.
    /// Sortie : contenu modifié, ou erreur si le contenu n'est pas du TOML valide.
    fn inserer_dans(&self, contenu: &str) -> Result<String, Box<dyn Error>> {
        let mut document: toml_edit::DocumentMut = contenu.parse()?;
        let telegram = document
            .entry("telegram")
            .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_mut()
            .ok_or("'telegram' n'est pas une table")?;
        let notifications = telegram
            .entry("notifications")
            .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_mut()
            .ok_or("'telegram.notifications' n'est pas une table")?;
        for (cle, valeur) in [
            ("engine_start", self.demarrage),
            ("engine_stop", self.arret),
            ("ui_connection", self.presence_ihm),
            ("trend_reversal", self.retournements),
            ("trend_warning", self.vigilance),
            ("trend_warning_global", self.vigilance_generale),
            ("trend_recovery", self.reprise),
        ] {
            // Remplace la valeur en gardant le commentaire éventuel de la ligne.
            match notifications
                .get_mut(cle)
                .and_then(toml_edit::Item::as_value_mut)
            {
                Some(existante) => {
                    let decor = existante.decor().clone();
                    *existante = toml_edit::Value::from(valeur);
                    *existante.decor_mut() = decor;
                }
                None => {
                    notifications.insert(cle, toml_edit::value(valeur));
                }
            }
        }
        Ok(document.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigurationJournaux {
    #[serde(rename = "retention_days")]
    pub jours_retention: usize,
}

impl Default for ConfigurationJournaux {
    fn default() -> Self {
        Self { jours_retention: 7 }
    }
}

/// Réglages de l'IHM (section `[ui]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigurationIhm {
    /// Intervalle de lecture de l'état du moteur, en millisecondes.
    #[serde(rename = "refresh_ms")]
    pub intervalle_actualisation_ms: u64,
}

impl Default for ConfigurationIhm {
    fn default() -> Self {
        Self {
            intervalle_actualisation_ms: 1000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigurationSources {
    #[serde(rename = "providers")]
    pub fournisseurs: Vec<Fournisseur>,
}

impl Default for ConfigurationSources {
    /// Construit la configuration de sources avec les trois fournisseurs actifs.
    ///
    /// Sortie : configuration par défaut contenant Binance, Kraken et Coinbase.
    fn default() -> Self {
        Self {
            fournisseurs: vec![
                Fournisseur::Binance,
                Fournisseur::Kraken,
                Fournisseur::Coinbase,
            ],
        }
    }
}

/// Paires surveillées (section `[pairs]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigurationPaires {
    /// Paires réelles, lues sur les plateformes.
    #[serde(rename = "symbols")]
    pub symboles: Vec<String>,
    /// Famille de chaque paire réelle (`[pairs.types]`) ; absente : exposition.
    #[serde(default)]
    pub types: BTreeMap<String, TypePaire>,
    /// Plateformes à interroger pour une paire (`[pairs.sources]`) ; absente : toutes.
    #[serde(default)]
    pub sources: BTreeMap<String, Vec<Fournisseur>>,
    /// Nombre minimal de sources concordantes pour une paire (`[pairs.sources_min]`) ;
    /// absent : 2 (ou 1 si une seule plateforme la fournit).
    #[serde(default)]
    pub sources_min: BTreeMap<String, usize>,
    /// Paires calculées dans le moteur à partir de deux paires réelles
    /// (`[pairs.synthetiques.<SYMBOLE>]`).
    #[serde(default)]
    pub synthetiques: BTreeMap<String, PaireSynthetique>,
}

/// Paire calculée : clôture = clôture du numérateur ÷ clôture du dénominateur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaireSynthetique {
    pub numerateur: String,
    pub denominateur: String,
    #[serde(rename = "type", default = "type_rotation")]
    pub type_paire: TypePaire,
}

fn type_rotation() -> TypePaire {
    TypePaire::Rotation
}

/// Nombre minimal de sources par défaut d'une paire.
pub const SOURCES_MIN_DEFAUT: usize = 2;

impl ConfigurationPaires {
    /// Famille d'une paire, réelle ou calculée.
    ///
    /// Entrée : symbole.
    /// Sortie : famille configurée, sinon exposition.
    pub fn type_de(&self, symbole: &str) -> TypePaire {
        let symbole = symbole.to_uppercase();
        self.synthetiques
            .get(&symbole)
            .map(|s| s.type_paire)
            .or_else(|| self.types.get(&symbole).copied())
            .unwrap_or_default()
    }

    /// Indique si une paire est calculée dans le moteur.
    pub fn est_synthetique(&self, symbole: &str) -> bool {
        self.synthetiques.contains_key(&symbole.to_uppercase())
    }

    /// Toutes les paires analysées : réelles puis calculées.
    pub fn toutes(&self) -> Vec<String> {
        self.symboles
            .iter()
            .map(|s| s.to_uppercase())
            .chain(self.synthetiques.keys().cloned())
            .collect()
    }

    /// Plateformes à utiliser pour une paire réelle parmi celles choisies.
    ///
    /// Entrées : symbole et plateformes choisies (IHM ou `[data_sources]`).
    /// Sortie : intersection, dans l'ordre des plateformes choisies.
    pub fn fournisseurs_de(&self, symbole: &str, choisis: &[Fournisseur]) -> Vec<Fournisseur> {
        match self.sources.get(&symbole.to_uppercase()) {
            Some(autorises) => choisis
                .iter()
                .copied()
                .filter(|f| autorises.contains(f))
                .collect(),
            None => choisis.to_vec(),
        }
    }

    /// Nombre minimal de sources concordantes d'une paire.
    pub fn sources_min_de(&self, symbole: &str) -> usize {
        self.sources_min
            .get(&symbole.to_uppercase())
            .copied()
            .unwrap_or(SOURCES_MIN_DEFAUT)
    }

    /// Normalise les symboles en majuscules (clés des tables comprises).
    fn normaliser(&mut self) {
        for s in &mut self.symboles {
            *s = s.trim().to_uppercase();
        }
        fn maj<V>(table: &mut BTreeMap<String, V>) {
            let anciennes = std::mem::take(table);
            *table = anciennes
                .into_iter()
                .map(|(k, v)| (k.trim().to_uppercase(), v))
                .collect();
        }
        maj(&mut self.types);
        maj(&mut self.sources);
        maj(&mut self.sources_min);
        maj(&mut self.synthetiques);
        for synthetique in self.synthetiques.values_mut() {
            synthetique.numerateur = synthetique.numerateur.trim().to_uppercase();
            synthetique.denominateur = synthetique.denominateur.trim().to_uppercase();
        }
    }

    /// Vérifie la cohérence des paires.
    fn valider(&self) -> Result<(), Box<dyn Error>> {
        if self.symboles.is_empty() {
            return Err("La liste 'pairs.symbols' ne peut pas être vide".into());
        }
        let reelles: std::collections::HashSet<&String> = self.symboles.iter().collect();
        for (symbole, synthetique) in &self.synthetiques {
            if reelles.contains(symbole) {
                return Err(format!(
                    "'pairs.synthetiques.{symbole}' : cette paire est déjà dans 'pairs.symbols' (paire réelle)"
                )
                .into());
            }
            for (role, composante) in [
                ("numerateur", &synthetique.numerateur),
                ("denominateur", &synthetique.denominateur),
            ] {
                if !reelles.contains(composante) {
                    return Err(format!(
                        "'pairs.synthetiques.{symbole}.{role}' = « {composante} » : cette paire n'est pas surveillée (absente de 'pairs.symbols')"
                    )
                    .into());
                }
            }
            if synthetique.numerateur == synthetique.denominateur {
                return Err(format!(
                    "'pairs.synthetiques.{symbole}' : numérateur et dénominateur identiques"
                )
                .into());
            }
        }
        for (table, cles) in [
            ("types", self.types.keys().collect::<Vec<_>>()),
            ("sources", self.sources.keys().collect()),
            ("sources_min", self.sources_min.keys().collect()),
        ] {
            if let Some(inconnue) = cles.into_iter().find(|k| !reelles.contains(k)) {
                return Err(format!(
                    "'pairs.{table}.{inconnue}' : paire absente de 'pairs.symbols'"
                )
                .into());
            }
        }
        for (symbole, sources) in &self.sources {
            if sources.is_empty() {
                return Err(format!("'pairs.sources.{symbole}' ne peut pas être vide").into());
            }
        }
        for (symbole, minimum) in &self.sources_min {
            if !(1..=3).contains(minimum) {
                return Err(format!(
                    "'pairs.sources_min.{symbole}' doit être compris entre 1 et 3"
                )
                .into());
            }
        }
        Ok(())
    }
}

/// Réglages communs des niveaux d'alerte (section `[alertes]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigurationAlertes {
    /// Nombre de paires d'exposition en vigilance dans le même sens qui déclenche la
    /// vigilance générale.
    pub min_paires_diffusion: usize,
}

impl Default for ConfigurationAlertes {
    fn default() -> Self {
        Self {
            min_paires_diffusion: 3,
        }
    }
}

/// Réglages du rapport de backtest (section `[backtest]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigurationBacktest {
    /// Frais par ordre (en %) de la simulation sortie/retour ; le premier est la référence.
    pub frais_pourcent: Vec<f64>,
    /// Jeux de réglages comparés au réglage en cours : `ancien` (EMA 200, Supertrend ×3,5,
    /// ADX 28, volume ×1,5), `nouveau` (EMA 50, Supertrend ×3,0, ADX 22, sans volume), ou le
    /// chemin d'un fichier au format `parametres.toml`.
    pub comparer: Vec<String>,
    /// Mouvement minimal (%) d'un retournement majeur et d'une alerte juste.
    pub seuil_retournement: f64,
    /// Bougies dans lesquelles ce mouvement doit survenir pour qu'une alerte soit juste.
    pub horizon: usize,
    /// Début de la seconde période du découpage (`AAAA-MM-JJ`), pour repérer le surajustement.
    pub debut_seconde_periode: String,
}

impl Default for ConfigurationBacktest {
    fn default() -> Self {
        Self {
            frais_pourcent: vec![0.25, 0.5, 1.0],
            comparer: vec!["ancien".into(), "nouveau".into()],
            seuil_retournement: 20.0,
            horizon: 30,
            debut_seconde_periode: "2024-01-01".into(),
        }
    }
}

impl ConfigurationBacktest {
    /// Valide les valeurs.
    ///
    /// Sortie : `Ok(())`, ou un message qui nomme la clé fautive.
    fn valider(&self) -> Result<(), Box<dyn Error>> {
        if self.frais_pourcent.is_empty()
            || self.frais_pourcent.iter().any(|f| !(0.0..10.0).contains(f))
        {
            return Err(
                "'backtest.frais_pourcent' doit contenir au moins une valeur entre 0 et 10 (%)"
                    .into(),
            );
        }
        if !(1.0..=90.0).contains(&self.seuil_retournement) {
            return Err("'backtest.seuil_retournement' doit être compris entre 1 et 90 (%)".into());
        }
        if !(1..=1000).contains(&self.horizon) {
            return Err("'backtest.horizon' doit être compris entre 1 et 1000 bougies".into());
        }
        if chrono::NaiveDate::parse_from_str(self.debut_seconde_periode.trim(), "%Y-%m-%d").is_err()
        {
            return Err(
                "'backtest.debut_seconde_periode' doit être une date au format AAAA-MM-JJ".into(),
            );
        }
        if self.comparer.iter().any(|j| j.trim().is_empty()) {
            return Err("'backtest.comparer' ne peut pas contenir de nom vide".into());
        }
        Ok(())
    }
}

/// Configuration des timeframes (section `[timeframes]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigurationUnitesTemps {
    #[serde(rename = "execution")]
    pub unite_execution: String,
}

/// Configuration de la stratégie (section `[strategy]` et ses sous-tables).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigurationStrategie {
    #[serde(rename = "min_score_alert")]
    pub score_min_alerte: u32,
    #[serde(rename = "macro_filter")]
    pub filtre_macro: ConfigurationMacro,
    pub adx: ConfigurationAdx,
    pub volume: ConfigurationVolume,
    /// Période des bougies (ex. `1h`) propre à ce paramétrage.
    #[serde(rename = "timeframe", default = "unite_temps_defaut")]
    pub unite_temps: String,
    /// Indicateurs de détection précoce et niveaux d'alerte (`[strategy.detection]`).
    #[serde(default)]
    pub detection: ConfigurationDetection,
}

/// Critère ADX exigé pour confirmer un retournement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModeAdx {
    /// ADX au-dessus du seuil (comportement historique).
    #[default]
    Seuil,
    /// DI+ au-dessus de DI− pour une hausse (l'inverse pour une baisse).
    Di,
    /// ADX en hausse sur 3 bougies.
    Pente,
}

impl ModeAdx {
    pub const TOUS: [ModeAdx; 3] = [ModeAdx::Seuil, ModeAdx::Di, ModeAdx::Pente];

    /// Libellé pour l'IHM.
    pub fn libelle(self) -> &'static str {
        match self {
            ModeAdx::Seuil => "seuil",
            ModeAdx::Di => "DI+/DI−",
            ModeAdx::Pente => "pente",
        }
    }
}

/// Réglages des indicateurs de détection précoce (section `[strategy.detection]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigurationDetection {
    /// Active les signaux précoces (sinon seuls les retournements confirmés sont signalés).
    #[serde(rename = "signaux_precoces_actifs")]
    pub actifs: bool,
    #[serde(rename = "rsi_period")]
    pub periode_rsi: u32,
    /// Bougies de chaque côté d'un pivot (plus haut / plus bas local).
    #[serde(rename = "pivot_fenetre")]
    pub fenetre_pivot: u32,
    /// Bougies de la fenêtre des extrêmes et période de l'ATR de l'écart extrême.
    #[serde(rename = "ecart_periode")]
    pub periode_ecart: u32,
    #[serde(rename = "ecart_atr_mult")]
    pub multiplicateur_ecart: f64,
    /// Bougies pendant lesquelles une divergence ou un croisement DI reste valable.
    #[serde(rename = "divergence_validite")]
    pub validite: u32,
    /// Signaux précoces concordants requis pour la vigilance.
    pub min_signaux_precoces: u32,
    pub adx_mode: ModeAdx,
}

impl Default for ConfigurationDetection {
    fn default() -> Self {
        Self {
            actifs: true,
            periode_rsi: 14,
            fenetre_pivot: 5,
            periode_ecart: 22,
            multiplicateur_ecart: 3.0,
            validite: 10,
            min_signaux_precoces: 2,
            adx_mode: ModeAdx::Seuil,
        }
    }
}

/// Fournit l'unité de temps utilisée par défaut lorsqu'elle n'est pas configurée.
///
/// Sortie : chaîne `1h`.
fn unite_temps_defaut() -> String {
    "1h".to_string()
}

/// Filtre macro basé sur l'EMA / Supertrend (section `[strategy.macro_filter]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigurationMacro {
    #[serde(rename = "ema_period")]
    pub periode_ema: u32,
    #[serde(rename = "use_supertrend")]
    pub utiliser_supertrend: bool,
    #[serde(rename = "supertrend_period", default = "periode_supertrend_defaut")]
    pub periode_supertrend: u32,
    #[serde(
        rename = "supertrend_multiplier",
        default = "multiplicateur_supertrend_defaut"
    )]
    pub multiplicateur_supertrend: f64,
}

/// Fournit la période Supertrend par défaut.
///
/// Sortie : période de 10 bougies.
fn periode_supertrend_defaut() -> u32 {
    10
}

/// Fournit le multiplicateur Supertrend par défaut.
///
/// Sortie : multiplicateur `3.0`.
fn multiplicateur_supertrend_defaut() -> f64 {
    3.0
}

/// Configuration de l'indicateur ADX (section `[strategy.adx]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigurationAdx {
    #[serde(rename = "period")]
    pub periode: u32,
    #[serde(rename = "min_threshold")]
    pub seuil_minimal: f64,
}

/// Configuration du filtre de volume (section `[strategy.volume]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigurationVolume {
    /// Critère volume exigé pour la confirmation (`active`) ; absent : activé, comme avant.
    #[serde(rename = "active", default = "vrai")]
    pub actif: bool,
    #[serde(rename = "sma_period")]
    pub periode_moyenne_mobile: u32,
    #[serde(rename = "multiplier")]
    pub multiplicateur: f64,
}

/// Valeur par défaut des interrupteurs absents des anciens fichiers.
///
/// Sortie : `true`.
fn vrai() -> bool {
    true
}

/// Configuration réseau (section `[network]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigurationReseau {
    #[serde(rename = "rate_limit_ms")]
    pub delai_limitation_debit_ms: u64,
    /// Proxy HTTP optionnel (ex. `http://127.0.0.1:9000`) ; à défaut, variables d'environnement.
    #[serde(default)]
    pub proxy: Option<String>,
}

impl ConfigurationApplication {
    /// Charge et parse la configuration depuis un fichier TOML sur disque,
    /// puis la valide.
    ///
    /// Entrée : chemin du fichier TOML.
    /// Sortie : configuration validée ou erreur de lecture, de parsing ou de validation.
    pub fn charger_config(chemin: &Path) -> Result<Self, Box<dyn Error>> {
        let contenu = fs::read_to_string(chemin).map_err(|erreur| {
            format!(
                "Impossible de lire le fichier de config '{}': {erreur}",
                chemin.display()
            )
        })?;

        let mut configuration: ConfigurationApplication =
            toml::from_str(&contenu).map_err(|erreur| {
                format!(
                    "Erreur de parsing TOML dans '{}': {erreur}",
                    chemin.display()
                )
            })?;
        configuration.paires.normaliser();
        configuration.valider()?;

        Ok(configuration)
    }

    /// Parse et valide une configuration TOML déjà en mémoire.
    ///
    /// Entrée : contenu TOML.
    /// Sortie : configuration validée ou erreur de parsing/validation.
    pub fn depuis_toml(contenu: &str) -> Result<Self, Box<dyn Error>> {
        let mut configuration: ConfigurationApplication = toml::from_str(contenu)?;
        configuration.paires.normaliser();
        configuration.valider()?;
        Ok(configuration)
    }

    /// Complète les identifiants Telegram depuis des sources hors dépôt, puis revalide.
    ///
    /// Priorité : variables `PREDICT_TELEGRAM_TOKEN` / `PREDICT_TELEGRAM_CHAT_ID`, puis le
    /// fichier `.telegram.toml` (section `[telegram]`, ignoré par git) du dossier indiqué,
    /// puis la section `[telegram]` de `config.toml`.
    ///
    /// Entrée : dossier où chercher `.telegram.toml`.
    /// Sortie : `Ok(())`, ou erreur de lecture/parsing du fichier ou de validation.
    pub fn appliquer_secrets_telegram(&mut self, dossier: &Path) -> Result<(), Box<dyn Error>> {
        #[derive(Deserialize)]
        struct FichierSecrets {
            #[serde(default)]
            telegram: ConfigurationTelegram,
        }

        let chemin = dossier.join(".telegram.toml");
        if chemin.is_file() {
            let contenu = fs::read_to_string(&chemin)
                .map_err(|erreur| format!("Impossible de lire '{}': {erreur}", chemin.display()))?;
            let secrets: FichierSecrets = toml::from_str(&contenu).map_err(|erreur| {
                format!(
                    "Erreur de parsing TOML dans '{}': {erreur}",
                    chemin.display()
                )
            })?;
            if !secrets.telegram.jeton_bot.trim().is_empty() {
                self.telegram.jeton_bot = secrets.telegram.jeton_bot;
            }
            if !secrets.telegram.identifiant_chat.trim().is_empty() {
                self.telegram.identifiant_chat = secrets.telegram.identifiant_chat;
            }
        }

        if let Ok(jeton) = std::env::var("PREDICT_TELEGRAM_TOKEN")
            && !jeton.trim().is_empty()
        {
            self.telegram.jeton_bot = jeton;
        }
        if let Ok(chat) = std::env::var("PREDICT_TELEGRAM_CHAT_ID")
            && !chat.trim().is_empty()
        {
            self.telegram.identifiant_chat = chat;
        }

        self.valider()
    }

    /// Valide la cohérence des valeurs de configuration.
    ///
    /// Entrée : configuration courante.
    /// Sortie : `Ok(())` si les paires, fournisseurs, périodes et stratégies sont valides.
    pub fn valider(&self) -> Result<(), Box<dyn Error>> {
        self.paires.valider()?;
        if self.alertes.min_paires_diffusion == 0 {
            return Err("'alertes.min_paires_diffusion' doit être supérieur à 0".into());
        }
        self.backtest.valider()?;

        if self.unites_temps.unite_execution.trim().is_empty() {
            return Err("'timeframes.execution' ne peut pas être vide".into());
        }

        if self.sources_donnees.fournisseurs.is_empty() {
            return Err("'data_sources.providers' ne peut pas être vide".into());
        }
        let fournisseurs: std::collections::HashSet<_> =
            self.sources_donnees.fournisseurs.iter().collect();
        if fournisseurs.len() != self.sources_donnees.fournisseurs.len() {
            return Err("'data_sources.providers' ne peut pas contenir de doublons".into());
        }

        let jeton_telegram_configure = !self.telegram.jeton_bot.trim().is_empty();
        let chat_telegram_configure = !self.telegram.identifiant_chat.trim().is_empty();
        if jeton_telegram_configure != chat_telegram_configure {
            return Err(
                "'telegram.bot_token' et 'telegram.chat_id' doivent être configurés ensemble"
                    .into(),
            );
        }

        if self.journaux.jours_retention == 0 {
            return Err("'logs.retention_days' doit être supérieur à 0".into());
        }

        if !(100..=60_000).contains(&self.ihm.intervalle_actualisation_ms) {
            return Err("'ui.refresh_ms' doit être compris entre 100 et 60000".into());
        }

        self.parametrages().valider()
    }

    /// Construit les paramétrages (défaut + réglages de paires) depuis la configuration.
    ///
    /// Entrée : configuration courante.
    /// Sortie : défaut issu de `[strategy]` ; les paires d'un bloc `[groups]` reçoivent le réglage
    /// du bloc, les `[overrides]` restant prioritaires.
    pub fn parametrages(&self) -> Parametrages {
        let mut generique = self.strategie.clone();
        generique.unite_temps = self.unites_temps.unite_execution.clone();
        Parametrages::depuis_niveaux(generique, &self.groupes, &self.surcharges)
    }
}

/// Réglage de confirmation de référence, pour comparer des jeux en backtest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReglageConfirmation {
    /// Réglage d'origine : EMA 200, Supertrend 10 ×3,5, ADX 14 ≥ 28, volume > 1,5 × SMA 20.
    Ancien,
    /// Réglage révisé le 20/12/2026 : EMA 50, Supertrend 10 ×3,0, ADX 14 ≥ 22, sans volume.
    Nouveau,
}

impl ReglageConfirmation {
    /// Réglage nommé dans `[backtest] comparer`.
    ///
    /// Entrée : nom (`ancien` ou `nouveau`, casse ignorée).
    /// Sortie : réglage, ou `None` pour un autre nom (chemin de fichier).
    pub fn depuis_nom(nom: &str) -> Option<Self> {
        match nom.trim().to_lowercase().as_str() {
            "ancien" => Some(Self::Ancien),
            "nouveau" => Some(Self::Nouveau),
            _ => None,
        }
    }

    /// Applique ce réglage de confirmation à une stratégie, sans toucher au reste (période,
    /// détection précoce).
    ///
    /// Entrée : stratégie de départ.
    /// Sortie : stratégie modifiée.
    pub fn appliquer(self, mut s: ConfigurationStrategie) -> ConfigurationStrategie {
        let (ema, multiplicateur, seuil, volume) = match self {
            Self::Ancien => (200, 3.5, 28.0, true),
            Self::Nouveau => (50, 3.0, 22.0, false),
        };
        s.filtre_macro.periode_ema = ema;
        s.filtre_macro.utiliser_supertrend = true;
        s.filtre_macro.periode_supertrend = 10;
        s.filtre_macro.multiplicateur_supertrend = multiplicateur;
        s.adx.periode = 14;
        s.adx.seuil_minimal = seuil;
        s.detection.adx_mode = ModeAdx::Seuil;
        s.volume.actif = volume;
        s.volume.periode_moyenne_mobile = 20;
        s.volume.multiplicateur = 1.5;
        s
    }
}

impl ConfigurationStrategie {
    /// Résumé des critères de confirmation, pour les messages et le rapport.
    ///
    /// Entrées : stratégie et présence d'un volume sur la paire.
    /// Sortie : texte court (ex. « EMA 50 + Supertrend ×3.0 + ADX ≥ 22 (volume ignoré) »).
    pub fn resume_confirmation(&self, volume_disponible: bool) -> String {
        let f = &self.filtre_macro;
        let mut texte = format!("EMA {}", f.periode_ema);
        if f.utiliser_supertrend {
            texte.push_str(&format!(
                " + Supertrend ×{:.1}",
                f.multiplicateur_supertrend
            ));
        }
        texte.push_str(&match self.detection.adx_mode {
            ModeAdx::Seuil => format!(" + ADX ≥ {:.0}", self.adx.seuil_minimal),
            ModeAdx::Di => " + DI dominant".to_string(),
            ModeAdx::Pente => " + ADX en hausse".to_string(),
        });
        if !volume_disponible {
            texte.push_str(" (sans volume : paire calculée)");
        } else if self.volume.actif {
            texte.push_str(&format!(
                " + volume > {:.1}× SMA",
                self.volume.multiplicateur
            ));
        } else {
            texte.push_str(" (volume ignoré)");
        }
        texte
    }

    /// Valide les valeurs ; `chemin` préfixe les messages (ex. `strategy`, `groups.alts.strategy`).
    ///
    /// Entrée : chemin de cette stratégie dans la configuration.
    /// Sortie : `Ok(())` si les seuils et périodes sont valides, sinon erreur contextualisée.
    pub fn valider(&self, chemin: &str) -> Result<(), Box<dyn Error>> {
        if self.unite_temps.trim().is_empty() {
            return Err(format!("'{chemin}.timeframe' ne peut pas être vide").into());
        }
        if self.score_min_alerte > 100 {
            return Err(
                format!("'{chemin}.min_score_alert' doit être compris entre 0 et 100").into(),
            );
        }
        if self.filtre_macro.periode_ema == 0 {
            return Err(
                format!("'{chemin}.macro_filter.ema_period' doit être supérieur à 0").into(),
            );
        }
        if self.filtre_macro.periode_supertrend == 0 {
            return Err(format!(
                "'{chemin}.macro_filter.supertrend_period' doit être supérieur à 0"
            )
            .into());
        }
        if self.filtre_macro.multiplicateur_supertrend <= 0.0 {
            return Err(format!(
                "'{chemin}.macro_filter.supertrend_multiplier' doit être strictement positif"
            )
            .into());
        }
        if self.adx.periode == 0 {
            return Err(format!("'{chemin}.adx.period' doit être supérieur à 0").into());
        }
        if self.adx.seuil_minimal < 0.0 {
            return Err(format!("'{chemin}.adx.min_threshold' ne peut pas être négatif").into());
        }
        if self.volume.periode_moyenne_mobile == 0 {
            return Err(format!("'{chemin}.volume.sma_period' doit être supérieur à 0").into());
        }
        if self.volume.multiplicateur <= 0.0 {
            return Err(
                format!("'{chemin}.volume.multiplier' doit être strictement positif").into(),
            );
        }
        let d = &self.detection;
        for (cle, valeur, min, max) in [
            ("rsi_period", d.periode_rsi, 2, 100),
            ("pivot_fenetre", d.fenetre_pivot, 1, 50),
            ("ecart_periode", d.periode_ecart, 2, 200),
            ("divergence_validite", d.validite, 1, 200),
            (
                "min_signaux_precoces",
                d.min_signaux_precoces,
                1,
                NOMBRE_SIGNAUX_PRECOCES,
            ),
        ] {
            if !(min..=max).contains(&valeur) {
                return Err(
                    format!("'{chemin}.{cle}' doit être compris entre {min} et {max}").into(),
                );
            }
        }
        if !(0.1..=20.0).contains(&d.multiplicateur_ecart) {
            return Err(
                format!("'{chemin}.ecart_atr_mult' doit être compris entre 0,1 et 20").into(),
            );
        }
        Ok(())
    }
}

/// Bloc de paires partageant un même paramétrage (section `[groups.<nom>]` de `config.toml`).
///
/// Conservé pour compatibilité : au chargement, le réglage du bloc est recopié dans chacune
/// de ses paires (voir [`ConfigurationApplication::parametrages`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfigurationGroupe {
    #[serde(rename = "symbols")]
    pub symboles: Vec<String>,
    /// Paramétrage du bloc ; à défaut, celui du générique.
    #[serde(rename = "strategy", default, skip_serializing_if = "Option::is_none")]
    pub strategie: Option<ConfigurationStrategie>,
}

/// Portée d'un réglage : le réglage par défaut ou celui d'une paire.
#[derive(Debug, Clone, PartialEq)]
pub enum Portee {
    Generique,
    Paire(String),
}

/// Réglages des indicateurs : un réglage par défaut et, éventuellement, un réglage propre
/// à chaque paire. Une paire sans réglage propre utilise le réglage par défaut.
///
/// Sur disque (`parametres.toml`) et sur le réseau, chaque réglage est une table plate :
/// copier les réglages d'une paire revient à dupliquer sa section et à changer son nom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "FichierParametrages", into = "FichierParametrages")]
pub struct Parametrages {
    pub generique: ConfigurationStrategie,
    pub paires: BTreeMap<String, ConfigurationStrategie>,
}

/// Format de `parametres.toml` : `[defaut]` puis une section `[paires.<SYMBOLE>]` par paire.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FichierParametrages {
    defaut: ReglageIndicateurs,
    #[serde(default)]
    paires: BTreeMap<String, ReglageIndicateurs>,
}

/// Réglage d'indicateurs sous forme plate (une seule table TOML, sans sous-table).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReglageIndicateurs {
    timeframe: String,
    min_score_alert: u32,
    ema_period: u32,
    use_supertrend: bool,
    #[serde(default = "periode_supertrend_defaut")]
    supertrend_period: u32,
    #[serde(default = "multiplicateur_supertrend_defaut")]
    supertrend_multiplier: f64,
    adx_period: u32,
    adx_min_threshold: f64,
    /// Absent (ancien fichier) : critère volume activé, comme avant.
    #[serde(default = "vrai")]
    volume_actif: bool,
    volume_sma_period: u32,
    volume_multiplier: f64,
    #[serde(default = "detection_defaut_actifs")]
    signaux_precoces_actifs: bool,
    #[serde(default = "detection_defaut_rsi")]
    rsi_period: u32,
    #[serde(default = "detection_defaut_pivot")]
    pivot_fenetre: u32,
    #[serde(default = "detection_defaut_ecart")]
    ecart_periode: u32,
    #[serde(default = "detection_defaut_ecart_mult")]
    ecart_atr_mult: f64,
    #[serde(default = "detection_defaut_validite")]
    divergence_validite: u32,
    #[serde(default = "detection_defaut_min_signaux")]
    min_signaux_precoces: u32,
    #[serde(default)]
    adx_mode: ModeAdx,
}

/// Nombre de signaux de détection précoce (structure, écart, divergence, croisement DI).
pub const NOMBRE_SIGNAUX_PRECOCES: u32 = 4;

fn detection_defaut_actifs() -> bool {
    ConfigurationDetection::default().actifs
}
fn detection_defaut_rsi() -> u32 {
    ConfigurationDetection::default().periode_rsi
}
fn detection_defaut_pivot() -> u32 {
    ConfigurationDetection::default().fenetre_pivot
}
fn detection_defaut_ecart() -> u32 {
    ConfigurationDetection::default().periode_ecart
}
fn detection_defaut_ecart_mult() -> f64 {
    ConfigurationDetection::default().multiplicateur_ecart
}
fn detection_defaut_validite() -> u32 {
    ConfigurationDetection::default().validite
}
fn detection_defaut_min_signaux() -> u32 {
    ConfigurationDetection::default().min_signaux_precoces
}

impl From<ConfigurationStrategie> for ReglageIndicateurs {
    fn from(s: ConfigurationStrategie) -> Self {
        Self {
            timeframe: s.unite_temps,
            min_score_alert: s.score_min_alerte,
            ema_period: s.filtre_macro.periode_ema,
            use_supertrend: s.filtre_macro.utiliser_supertrend,
            supertrend_period: s.filtre_macro.periode_supertrend,
            supertrend_multiplier: s.filtre_macro.multiplicateur_supertrend,
            adx_period: s.adx.periode,
            adx_min_threshold: s.adx.seuil_minimal,
            volume_actif: s.volume.actif,
            volume_sma_period: s.volume.periode_moyenne_mobile,
            volume_multiplier: s.volume.multiplicateur,
            signaux_precoces_actifs: s.detection.actifs,
            rsi_period: s.detection.periode_rsi,
            pivot_fenetre: s.detection.fenetre_pivot,
            ecart_periode: s.detection.periode_ecart,
            ecart_atr_mult: s.detection.multiplicateur_ecart,
            divergence_validite: s.detection.validite,
            min_signaux_precoces: s.detection.min_signaux_precoces,
            adx_mode: s.detection.adx_mode,
        }
    }
}

impl From<ReglageIndicateurs> for ConfigurationStrategie {
    fn from(r: ReglageIndicateurs) -> Self {
        Self {
            score_min_alerte: r.min_score_alert,
            filtre_macro: ConfigurationMacro {
                periode_ema: r.ema_period,
                utiliser_supertrend: r.use_supertrend,
                periode_supertrend: r.supertrend_period,
                multiplicateur_supertrend: r.supertrend_multiplier,
            },
            adx: ConfigurationAdx {
                periode: r.adx_period,
                seuil_minimal: r.adx_min_threshold,
            },
            volume: ConfigurationVolume {
                actif: r.volume_actif,
                periode_moyenne_mobile: r.volume_sma_period,
                multiplicateur: r.volume_multiplier,
            },
            unite_temps: r.timeframe,
            detection: ConfigurationDetection {
                actifs: r.signaux_precoces_actifs,
                periode_rsi: r.rsi_period,
                fenetre_pivot: r.pivot_fenetre,
                periode_ecart: r.ecart_periode,
                multiplicateur_ecart: r.ecart_atr_mult,
                validite: r.divergence_validite,
                min_signaux_precoces: r.min_signaux_precoces,
                adx_mode: r.adx_mode,
            },
        }
    }
}

impl From<Parametrages> for FichierParametrages {
    fn from(p: Parametrages) -> Self {
        Self {
            defaut: p.generique.into(),
            paires: p.paires.into_iter().map(|(k, v)| (k, v.into())).collect(),
        }
    }
}

impl TryFrom<FichierParametrages> for Parametrages {
    type Error = String;

    fn try_from(f: FichierParametrages) -> Result<Self, String> {
        let parametrages = Self {
            generique: f.defaut.into(),
            paires: f
                .paires
                .into_iter()
                .map(|(k, v)| (k.to_uppercase(), v.into()))
                .collect(),
        };
        parametrages.valider().map_err(|e| e.to_string())?;
        Ok(parametrages)
    }
}

/// Ancien format de `parametres.toml` (`[strategy]`, `[groups]`, `[overrides]`), relu pour migration.
#[derive(Deserialize)]
struct AncienFichierParametrages {
    strategy: ConfigurationStrategie,
    #[serde(default)]
    groups: BTreeMap<String, ConfigurationGroupe>,
    #[serde(default)]
    overrides: BTreeMap<String, ConfigurationStrategie>,
}

impl Parametrages {
    /// Construit des paramétrages à partir d'un réglage par défaut, de blocs et de réglages de paires.
    ///
    /// Entrées : réglage par défaut, blocs de paires et réglages propres (prioritaires sur les blocs).
    /// Sortie : paramétrages où chaque paire d'un bloc reçoit le réglage du bloc.
    fn depuis_niveaux(
        generique: ConfigurationStrategie,
        groupes: &BTreeMap<String, ConfigurationGroupe>,
        surcharges: &BTreeMap<String, ConfigurationStrategie>,
    ) -> Self {
        let mut paires = BTreeMap::new();
        for groupe in groupes.values() {
            if let Some(s) = &groupe.strategie {
                for symbole in &groupe.symboles {
                    paires
                        .entry(symbole.to_uppercase())
                        .or_insert_with(|| s.clone());
                }
            }
        }
        for (symbole, s) in surcharges {
            paires.insert(symbole.to_uppercase(), s.clone());
        }
        Self { generique, paires }
    }

    /// Regroupe les symboles par période effective, pour ouvrir un flux par période.
    ///
    /// Entrée : symboles à regrouper.
    /// Sortie : table associant chaque unité de temps à ses symboles.
    pub fn par_unite(&self, symboles: &[String]) -> BTreeMap<String, Vec<String>> {
        let mut groupes: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for s in symboles {
            groupes
                .entry(self.resoudre(s).unite_temps.clone())
                .or_default()
                .push(s.clone());
        }
        groupes
    }

    /// Résout le réglage effectif d'une paire : son réglage propre, sinon le réglage par défaut.
    ///
    /// Entrée : symbole de la paire.
    /// Sortie : référence à la stratégie applicable.
    pub fn resoudre(&self, symbole: &str) -> &ConfigurationStrategie {
        self.paires
            .get(&symbole.to_uppercase())
            .unwrap_or(&self.generique)
    }

    /// Lit le réglage effectif d'une portée.
    ///
    /// Entrée : portée à consulter.
    /// Sortie : copie de la stratégie effective pour cette portée.
    pub fn lire(&self, portee: &Portee) -> ConfigurationStrategie {
        match portee {
            Portee::Generique => self.generique.clone(),
            Portee::Paire(symbole) => self.resoudre(symbole).clone(),
        }
    }

    /// Enregistre un réglage pour le défaut ou pour une paire.
    ///
    /// Entrées : portée ciblée et réglage à appliquer.
    /// Sortie : met à jour les paramétrages ; une paire reçoit ainsi un réglage propre.
    pub fn ecrire(&mut self, portee: &Portee, strategie: ConfigurationStrategie) {
        match portee {
            Portee::Generique => self.generique = strategie,
            Portee::Paire(symbole) => {
                self.paires.insert(symbole.to_uppercase(), strategie);
            }
        }
    }

    /// Copie le réglage effectif d'une portée vers une liste de paires.
    ///
    /// Entrées : portée source et symboles cibles (la source elle-même est ignorée).
    /// Sortie : chaque cible reçoit un réglage propre identique à la source.
    pub fn copier(&mut self, source: &Portee, cibles: &[String]) {
        let reglage = self.lire(source);
        for cible in cibles {
            let cible = cible.to_uppercase();
            if *source != Portee::Paire(cible.clone()) {
                self.paires.insert(cible, reglage.clone());
            }
        }
    }

    /// Supprime le réglage propre d'une paire, qui revient au réglage par défaut.
    ///
    /// Entrée : portée à réinitialiser (sans effet sur le défaut).
    /// Sortie : retire le réglage propre de la paire s'il existe.
    pub fn reinitialiser(&mut self, portee: &Portee) {
        if let Portee::Paire(symbole) = portee {
            self.paires.remove(&symbole.to_uppercase());
        }
    }

    /// Indique si une portée possède un réglage explicite.
    ///
    /// Entrée : portée à vérifier.
    /// Sortie : `true` si le réglage est défini directement (le défaut l'est toujours).
    pub fn a_un_reglage_propre(&self, portee: &Portee) -> bool {
        match portee {
            Portee::Generique => true,
            Portee::Paire(symbole) => self.paires.contains_key(&symbole.to_uppercase()),
        }
    }

    /// Valide le réglage par défaut et celui de chaque paire.
    ///
    /// Sortie : `Ok(())` si chaque stratégie est cohérente, sinon la première erreur rencontrée.
    pub fn valider(&self) -> Result<(), Box<dyn Error>> {
        self.generique.valider("defaut")?;
        for (symbole, s) in &self.paires {
            s.valider(&format!("paires.{symbole}"))?;
        }
        Ok(())
    }

    /// Lit des paramétrages au format TOML (format actuel, ou ancien format migré).
    ///
    /// Entrée : contenu TOML.
    /// Sortie : paramétrages valides, ou erreur de parsing/validation.
    pub fn depuis_toml(contenu: &str) -> Result<Self, Box<dyn Error>> {
        let valeur: toml::Table = toml::from_str(contenu)?;
        if valeur.contains_key("strategy") {
            let ancien: AncienFichierParametrages = valeur.try_into()?;
            let mut p = Self::depuis_niveaux(ancien.strategy, &ancien.groups, &ancien.overrides);
            // L'ancien format recopiait le générique dans chaque paire : ces copies sont retirées
            // pour que ces paires suivent de nouveau le réglage par défaut.
            let generique = p.generique.clone();
            p.paires.retain(|_, s| *s != generique);
            p.valider()?;
            return Ok(p);
        }
        Ok(valeur.try_into()?)
    }

    /// Convertit les paramétrages en TOML lisible, précédé d'un en-tête explicatif.
    ///
    /// Sortie : contenu prêt à être écrit dans `parametres.toml`.
    pub fn vers_toml(&self) -> Result<String, Box<dyn Error>> {
        const EN_TETE: &str = "\
# Réglages des indicateurs, enregistrés par l'IHM (prioritaires sur config.toml).
# [defaut] s'applique à toute paire qui n'a pas sa propre section [paires.<SYMBOLE>].
# Pour copier les réglages d'une paire vers une autre : dupliquer sa section et changer
# le symbole. Pour revenir au défaut : supprimer la section de la paire.

";
        Ok(format!("{EN_TETE}{}", toml::to_string_pretty(self)?))
    }

    /// Charge et valide une sauvegarde de paramétrages.
    ///
    /// Entrée : chemin du fichier.
    /// Sortie : paramétrages valides, ou erreur de lecture/parsing/validation.
    pub fn charger(chemin: &Path) -> Result<Self, Box<dyn Error>> {
        let contenu = fs::read_to_string(chemin)?;
        Self::depuis_toml(&contenu).map_err(|erreur| {
            format!(
                "Paramétrages invalides dans '{}': {erreur}",
                chemin.display()
            )
            .into()
        })
    }

    /// Valide puis écrit les paramétrages sur disque (écriture atomique via un fichier temporaire).
    ///
    /// Entrée : chemin du fichier de sauvegarde.
    /// Sortie : `Ok(())` si l'écriture réussit, sinon une erreur de validation, sérialisation ou I/O.
    pub fn sauvegarder(&self, chemin: &Path) -> Result<(), Box<dyn Error>> {
        self.valider()?;
        let temporaire = chemin.with_extension("toml.tmp");
        fs::write(&temporaire, self.vers_toml()?)?;
        fs::rename(&temporaire, chemin)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toml_exemple() -> &'static str {
        r#"
        [pairs]
        symbols = ["BTCUSDT", "ETHUSDT"]

        [timeframes]
        execution = "1h"

        [strategy]
        min_score_alert = 80

        [strategy.macro_filter]
        ema_period = 200
        use_supertrend = true
        supertrend_period = 10
        supertrend_multiplier = 3.0
        [strategy.adx]
        period = 14
        min_threshold = 22.0

        [strategy.volume]
        sma_period = 20
        multiplier = 1.2

        [network]
        rate_limit_ms = 200
        "#
    }

    #[test]
    fn analyse_et_valide_la_configuration_exemple() {
        let configuration: ConfigurationApplication =
            toml::from_str(toml_exemple()).expect("doit parser");
        configuration.valider().expect("doit être valide");

        assert_eq!(configuration.paires.symboles.len(), 2);
        assert_eq!(configuration.unites_temps.unite_execution, "1h");
        assert_eq!(configuration.strategie.score_min_alerte, 80);
        assert!(configuration.strategie.filtre_macro.utiliser_supertrend);
        assert_eq!(configuration.strategie.filtre_macro.periode_supertrend, 10);
        assert_eq!(
            configuration
                .strategie
                .filtre_macro
                .multiplicateur_supertrend,
            3.0
        );
        assert_eq!(configuration.strategie.adx.periode, 14);
        assert_eq!(configuration.strategie.volume.periode_moyenne_mobile, 20);
        assert_eq!(configuration.reseau.delai_limitation_debit_ms, 200);
        assert!(configuration.telegram.jeton_bot.is_empty());
        assert!(configuration.telegram.identifiant_chat.is_empty());
        assert_eq!(configuration.journaux.jours_retention, 7);
        assert_eq!(
            configuration.sources_donnees.fournisseurs,
            vec![
                Fournisseur::Binance,
                Fournisseur::Kraken,
                Fournisseur::Coinbase
            ]
        );
    }

    #[test]
    fn lit_et_valide_les_identifiants_telegram() {
        let toml = toml_exemple().replace(
            "[network]",
            "[telegram]\nbot_token = \"token-test\"\nchat_id = \"12345\"\n\n[network]",
        );
        let configuration = ConfigurationApplication::depuis_toml(&toml).unwrap();
        assert_eq!(configuration.telegram.jeton_bot, "token-test");
        assert_eq!(configuration.telegram.identifiant_chat, "12345");

        let incomplet = toml.replace("chat_id = \"12345\"", "chat_id = \"\"");
        assert!(ConfigurationApplication::depuis_toml(&incomplet).is_err());
    }

    #[test]
    fn enregistre_le_choix_des_notifications_en_gardant_le_reste() {
        let reelle = include_str!("../config.toml");
        let choix = ChoixNotifications {
            demarrage: false,
            retournements: false,
            ..ChoixNotifications::default()
        };
        let modifiee = choix.inserer_dans(reelle).unwrap();
        let relue = ConfigurationApplication::depuis_toml(&modifiee).unwrap();
        assert_eq!(relue.telegram.notifications, choix);
        // Seules les deux valeurs changent ; commentaires et alignement restent.
        let differences: Vec<_> = reelle
            .lines()
            .zip(modifiee.lines())
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(differences.len(), 2, "{differences:?}");
        assert!(differences[0].1.starts_with("engine_start = false    #"));
        assert_eq!(reelle.lines().count(), modifiee.lines().count());

        // Section absente : elle est ajoutée.
        let sans_section = choix.inserer_dans(toml_exemple()).unwrap();
        let relue = ConfigurationApplication::depuis_toml(&sans_section).unwrap();
        assert_eq!(relue.telegram.notifications, choix);
        // Absente du fichier : tout est envoyé.
        let defaut = ConfigurationApplication::depuis_toml(toml_exemple()).unwrap();
        assert_eq!(defaut.telegram.notifications, ChoixNotifications::default());
    }

    #[test]
    fn lit_et_valide_la_retention_des_journaux() {
        let toml = toml_exemple().replace("[network]", "[logs]\nretention_days = 14\n\n[network]");
        let configuration = ConfigurationApplication::depuis_toml(&toml).unwrap();
        assert_eq!(configuration.journaux.jours_retention, 14);

        let invalide = toml.replace("retention_days = 14", "retention_days = 0");
        assert!(ConfigurationApplication::depuis_toml(&invalide).is_err());
    }

    #[test]
    fn valide_la_configuration_reelle_avec_les_trois_sources() {
        let configuration =
            ConfigurationApplication::depuis_toml(include_str!("../config.toml")).unwrap();
        assert_eq!(
            configuration.sources_donnees.fournisseurs,
            vec![
                Fournisseur::Binance,
                Fournisseur::Kraken,
                Fournisseur::Coinbase
            ]
        );
    }

    #[test]
    fn lit_les_fournisseurs_de_donnees_configures() {
        let toml = toml_exemple().replace(
            "[network]",
            "[data_sources]\nproviders = [\"binance\", \"kraken\", \"coinbase\"]\n\n[network]",
        );
        let configuration = ConfigurationApplication::depuis_toml(&toml).unwrap();
        assert_eq!(
            configuration.sources_donnees.fournisseurs,
            vec![
                Fournisseur::Binance,
                Fournisseur::Kraken,
                Fournisseur::Coinbase
            ]
        );
    }

    #[test]
    fn rejette_une_liste_de_symboles_vide() {
        let mut configuration: ConfigurationApplication = toml::from_str(toml_exemple()).unwrap();
        configuration.paires.symboles.clear();
        assert!(configuration.valider().is_err());
    }

    #[test]
    fn un_bloc_est_recopie_dans_ses_paires_et_la_surcharge_reste_prioritaire() {
        let mut configuration: ConfigurationApplication = toml::from_str(toml_exemple()).unwrap();
        let mut bloc = configuration.strategie.clone();
        bloc.adx.periode = 20;
        configuration.groupes.insert(
            "majeures".into(),
            ConfigurationGroupe {
                symboles: vec!["BTCUSDT".into(), "ETHUSDT".into()],
                strategie: Some(bloc),
            },
        );
        let mut paire = configuration.strategie.clone();
        paire.adx.periode = 30;
        configuration.surcharges.insert("btcusdt".into(), paire);
        let p = configuration.parametrages();
        assert_eq!(p.resoudre("BTCUSDT").adx.periode, 30);
        assert_eq!(p.resoudre("ethusdt").adx.periode, 20);
        assert_eq!(p.resoudre("SOLUSDT").adx.periode, 14);
    }

    #[test]
    fn une_paire_sans_reglage_propre_suit_le_defaut() {
        let configuration: ConfigurationApplication = toml::from_str(toml_exemple()).unwrap();
        let mut p = configuration.parametrages();
        assert!(p.paires.is_empty());
        p.generique.adx.periode = 99;
        assert_eq!(p.resoudre("BTCUSDT").adx.periode, 99);

        let mut propre = p.generique.clone();
        propre.adx.periode = 7;
        p.ecrire(&Portee::Paire("btcusdt".into()), propre);
        assert_eq!(p.resoudre("BTCUSDT").adx.periode, 7);
        p.reinitialiser(&Portee::Paire("BTCUSDT".into()));
        assert_eq!(p.resoudre("BTCUSDT").adx.periode, 99);
    }

    #[test]
    fn copie_le_reglage_d_une_paire_vers_d_autres() {
        let configuration: ConfigurationApplication = toml::from_str(toml_exemple()).unwrap();
        let mut p = configuration.parametrages();
        let mut source = p.generique.clone();
        source.volume.multiplicateur = 2.5;
        p.ecrire(&Portee::Paire("BTCUSDT".into()), source.clone());
        p.copier(
            &Portee::Paire("BTCUSDT".into()),
            &["ethusdt".into(), "BTCUSDT".into(), "SOLUSDT".into()],
        );
        assert_eq!(p.resoudre("ETHUSDT"), &source);
        assert_eq!(p.resoudre("SOLUSDT"), &source);
        // La copie est indépendante de la source.
        p.generique.volume.multiplicateur = 9.0;
        assert_eq!(p.resoudre("ETHUSDT").volume.multiplicateur, 2.5);
    }

    #[test]
    fn sauvegarde_dans_un_format_plat_et_rechargement() {
        let configuration: ConfigurationApplication = toml::from_str(toml_exemple()).unwrap();
        let mut p = configuration.parametrages();
        p.ecrire(&Portee::Paire("ETHUSDT".into()), {
            let mut s = p.generique.clone();
            s.volume.multiplicateur = 2.0;
            s
        });
        let texte = p.vers_toml().unwrap();
        assert!(texte.contains("[defaut]"));
        assert!(texte.contains("[paires.ETHUSDT]"));
        assert!(
            !texte.contains(".adx]"),
            "aucune sous-table attendue :\n{texte}"
        );

        let chemin = std::env::temp_dir().join("predict_parametres_test.toml");
        p.sauvegarder(&chemin).unwrap();
        let relu = Parametrages::charger(&chemin).unwrap();
        let _ = std::fs::remove_file(&chemin);
        assert_eq!(relu, p);

        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Parametrages>(&json).unwrap(), p);
    }

    #[test]
    fn une_section_copiee_a_la_main_est_relue() {
        let texte = r#"
            [defaut]
            timeframe = "1h"
            min_score_alert = 80
            ema_period = 200
            use_supertrend = true
            adx_period = 14
            adx_min_threshold = 22.0
            volume_sma_period = 20
            volume_multiplier = 1.2

            [paires.solEur]
            timeframe = "4h"
            min_score_alert = 70
            ema_period = 100
            use_supertrend = false
            adx_period = 10
            adx_min_threshold = 20.0
            volume_sma_period = 30
            volume_multiplier = 1.5
        "#;
        let p = Parametrages::depuis_toml(texte).unwrap();
        assert_eq!(p.resoudre("SOLEUR").unite_temps, "4h");
        assert_eq!(p.resoudre("SOLEUR").filtre_macro.periode_supertrend, 10);
        assert_eq!(p.resoudre("BTCEUR").unite_temps, "1h");

        let faute = texte.replace("adx_period = 10", "adx_periode = 10");
        assert!(Parametrages::depuis_toml(&faute).is_err());
        let invalide = texte.replace("adx_period = 10", "adx_period = 0");
        assert!(Parametrages::depuis_toml(&invalide).is_err());
    }

    #[test]
    fn valide_le_fichier_parametres_reel() {
        Parametrages::depuis_toml(include_str!("../parametres.toml")).unwrap();
    }

    #[test]
    fn migre_l_ancien_format_de_sauvegarde() {
        let ancien = r#"
            [strategy]
            min_score_alert = 80
            timeframe = "1h"
            [strategy.macro_filter]
            ema_period = 200
            use_supertrend = true
            [strategy.adx]
            period = 14
            min_threshold = 22.0
            [strategy.volume]
            sma_period = 20
            multiplier = 1.2

            [groups.alts]
            symbols = ["SOLEUR"]
            [groups.alts.strategy]
            min_score_alert = 70
            timeframe = "4h"
            [groups.alts.strategy.macro_filter]
            ema_period = 100
            use_supertrend = false
            [groups.alts.strategy.adx]
            period = 14
            min_threshold = 20.0
            [groups.alts.strategy.volume]
            sma_period = 20
            multiplier = 1.2

            [overrides.BTCEUR]
            min_score_alert = 80
            timeframe = "1h"
            [overrides.BTCEUR.macro_filter]
            ema_period = 200
            use_supertrend = true
            [overrides.BTCEUR.adx]
            period = 14
            min_threshold = 22.0
            [overrides.BTCEUR.volume]
            sma_period = 20
            multiplier = 1.2
        "#;
        let p = Parametrages::depuis_toml(ancien).unwrap();
        // BTCEUR était une simple copie du générique : elle suit de nouveau le défaut.
        assert_eq!(p.paires.keys().collect::<Vec<_>>(), vec!["SOLEUR"]);
        assert_eq!(p.resoudre("SOLEUR").unite_temps, "4h");
    }

    #[test]
    fn rejette_un_score_minimal_alerte_invalide() {
        let mut configuration: ConfigurationApplication = toml::from_str(toml_exemple()).unwrap();
        configuration.strategie.score_min_alerte = 150;
        assert!(configuration.valider().is_err());
    }

    #[test]
    fn rejette_les_fournisseurs_vides_ou_dupliques() {
        let mut configuration: ConfigurationApplication = toml::from_str(toml_exemple()).unwrap();
        configuration.sources_donnees.fournisseurs.clear();
        assert!(configuration.valider().is_err());

        configuration.sources_donnees.fournisseurs =
            vec![Fournisseur::Binance, Fournisseur::Binance];
        assert!(configuration.valider().is_err());
    }

    #[test]
    fn une_ancienne_configuration_sans_familles_garde_ses_paires_en_exposition() {
        let configuration = ConfigurationApplication::depuis_toml(toml_exemple()).unwrap();
        let paires = &configuration.paires;
        assert_eq!(paires.toutes(), vec!["BTCUSDT", "ETHUSDT"]);
        assert_eq!(paires.type_de("btcusdt"), TypePaire::Exposition);
        assert!(!paires.est_synthetique("ETHUSDT"));
        assert_eq!(paires.sources_min_de("BTCUSDT"), SOURCES_MIN_DEFAUT);
        assert_eq!(configuration.alertes.min_paires_diffusion, 3);
        assert_eq!(
            configuration.strategie.detection,
            ConfigurationDetection::default()
        );
    }

    #[test]
    fn la_configuration_reelle_declare_familles_sources_et_paires_calculees() {
        let configuration =
            ConfigurationApplication::depuis_toml(include_str!("../config.toml")).unwrap();
        let paires = &configuration.paires;
        assert_eq!(paires.type_de("PAXGEUR"), TypePaire::Refuge);
        assert_eq!(paires.type_de("ETHBTC"), TypePaire::Rotation);
        assert_eq!(paires.type_de("PAXGBTC"), TypePaire::Refuge);
        assert_eq!(paires.type_de("BTCEUR"), TypePaire::Exposition);
        assert!(paires.est_synthetique("SOLBTC"));
        assert!(paires.toutes().contains(&"XRPBTC".to_string()));
        let toutes = [
            Fournisseur::Binance,
            Fournisseur::Kraken,
            Fournisseur::Coinbase,
        ];
        assert_eq!(
            paires.fournisseurs_de("paxgeur", &toutes),
            vec![Fournisseur::Kraken]
        );
        assert_eq!(paires.fournisseurs_de("BTCEUR", &toutes), toutes.to_vec());
        // Kraken décoché dans l'IHM : PAXGEUR n'a plus aucune plateforme.
        assert!(
            paires
                .fournisseurs_de("PAXGEUR", &[Fournisseur::Binance])
                .is_empty()
        );
        assert_eq!(paires.sources_min_de("PAXGEUR"), 1);
    }

    #[test]
    fn rejette_une_paire_calculee_incoherente() {
        let base = toml_exemple();
        let avec = |synthetique: &str| format!("{base}\n{synthetique}");

        // Correcte, en minuscules : normalisée puis acceptée.
        let correcte = ConfigurationApplication::depuis_toml(&avec(
            "[pairs.synthetiques.ethbtc]\nnumerateur = \"ethusdt\"\ndenominateur = \"btcusdt\"",
        ))
        .unwrap();
        assert_eq!(correcte.paires.type_de("ETHBTC"), TypePaire::Rotation);

        // Composante non surveillée.
        let erreur = ConfigurationApplication::depuis_toml(&avec(
            "[pairs.synthetiques.SOLBTC]\nnumerateur = \"SOLUSDT\"\ndenominateur = \"BTCUSDT\"",
        ))
        .unwrap_err()
        .to_string();
        assert!(erreur.contains("SOLUSDT"), "{erreur}");

        // Même symbole qu'une paire réelle.
        assert!(
            ConfigurationApplication::depuis_toml(&avec(
                "[pairs.synthetiques.ETHUSDT]\nnumerateur = \"ETHUSDT\"\ndenominateur = \"BTCUSDT\"",
            ))
            .is_err()
        );
    }

    #[test]
    fn un_fichier_parametres_sans_reglages_de_detection_reste_lisible() {
        let texte = r#"
            [defaut]
            timeframe = "1d"
            min_score_alert = 85
            ema_period = 200
            use_supertrend = true
            supertrend_period = 10
            supertrend_multiplier = 3.5
            adx_period = 14
            adx_min_threshold = 28.0
            volume_sma_period = 20
            volume_multiplier = 1.5
        "#;
        let p = Parametrages::depuis_toml(texte).unwrap();
        assert_eq!(p.generique.detection, ConfigurationDetection::default());
        assert_eq!(p.generique.detection.adx_mode, ModeAdx::Seuil);

        let avec_mode = format!("{texte}\nadx_mode = \"pente\"\nrsi_period = 21\n");
        let p = Parametrages::depuis_toml(&avec_mode).unwrap();
        assert_eq!(p.generique.detection.adx_mode, ModeAdx::Pente);
        assert_eq!(p.generique.detection.periode_rsi, 21);
        assert!(Parametrages::depuis_toml(&format!("{texte}\nrsi_period = 1\n")).is_err());
        // Ancien fichier sans volume_actif : le critère volume reste exigé, comme avant.
        assert!(p.generique.volume.actif);
        let sans_volume = format!("{texte}\nvolume_actif = false\n");
        let p = Parametrages::depuis_toml(&sans_volume).unwrap();
        assert!(!p.generique.volume.actif);
        // Aller-retour : la clé est réécrite.
        assert!(p.vers_toml().unwrap().contains("volume_actif = false"));
    }

    #[test]
    fn nouveaux_reglages_par_defaut_et_ancienne_configuration() {
        // config.toml et parametres.toml livrés : réglage révisé le 20/12/2026.
        let config = ConfigurationApplication::depuis_toml(include_str!("../config.toml")).unwrap();
        let fichier = Parametrages::depuis_toml(include_str!("../parametres.toml")).unwrap();
        for s in [&config.parametrages().generique, &fichier.generique] {
            assert_eq!(s.filtre_macro.periode_ema, 50);
            assert_eq!(s.filtre_macro.multiplicateur_supertrend, 3.0);
            assert_eq!(s.adx.seuil_minimal, 22.0);
            assert!(!s.volume.actif);
            assert_eq!(s.unite_temps, "1d");
        }
        assert!(
            fichier.paires.is_empty(),
            "toutes les paires suivent le défaut"
        );
        let n = config.telegram.notifications;
        assert!(n.retournements && n.reprise);
        assert!(!n.vigilance && !n.vigilance_generale);
        assert_eq!(config.backtest.comparer, ["ancien", "nouveau"]);

        // Ancienne configuration sans [backtest] ni [strategy.volume] active ni notifications :
        // volume exigé, niveaux précoces non envoyés, rapport par défaut.
        let ancienne = ConfigurationApplication::depuis_toml(toml_exemple()).unwrap();
        assert!(ancienne.strategie.volume.actif);
        assert_eq!(ancienne.backtest, ConfigurationBacktest::default());
        let n = ancienne.telegram.notifications;
        assert!(n.retournements && n.reprise && !n.vigilance && !n.vigilance_generale);
    }

    #[test]
    fn valide_la_section_backtest() {
        let avec = |section: &str| {
            ConfigurationApplication::depuis_toml(&format!(
                "{}\n[backtest]\n{section}\n",
                toml_exemple()
            ))
        };
        assert!(avec("frais_pourcent = [0.1]").is_ok());
        assert!(avec("frais_pourcent = []").is_err());
        assert!(avec("frais_pourcent = [-1.0]").is_err());
        assert!(avec("horizon = 0").is_err());
        assert!(avec("seuil_retournement = 0.5").is_err());
        assert!(avec("debut_seconde_periode = \"2024\"").is_err());
        assert!(avec("comparer = [\"\"]").is_err());
    }

    #[test]
    fn reglages_de_reference_ancien_et_nouveau() {
        let base = ConfigurationApplication::depuis_toml(toml_exemple())
            .unwrap()
            .parametrages()
            .generique;
        let ancien = ReglageConfirmation::Ancien.appliquer(base.clone());
        assert_eq!(
            (
                ancien.filtre_macro.periode_ema,
                ancien.adx.seuil_minimal,
                ancien.volume.actif
            ),
            (200, 28.0, true)
        );
        assert_eq!(ancien.filtre_macro.multiplicateur_supertrend, 3.5);
        let nouveau = ReglageConfirmation::depuis_nom(" Nouveau ")
            .unwrap()
            .appliquer(base.clone());
        assert_eq!(
            (
                nouveau.filtre_macro.periode_ema,
                nouveau.adx.seuil_minimal,
                nouveau.volume.actif
            ),
            (50, 22.0, false)
        );
        // Le reste (période, détection) est conservé.
        assert_eq!(nouveau.unite_temps, base.unite_temps);
        assert_eq!(nouveau.detection.periode_rsi, base.detection.periode_rsi);
        assert!(ReglageConfirmation::depuis_nom("parametres_test.toml").is_none());
        assert_eq!(
            nouveau.resume_confirmation(true),
            "EMA 50 + Supertrend ×3.0 + ADX ≥ 22 (volume ignoré)"
        );
        assert!(
            ancien
                .resume_confirmation(true)
                .ends_with("+ volume > 1.5× SMA")
        );
        assert!(ancien.resume_confirmation(false).contains("paire calculée"));
    }
}
