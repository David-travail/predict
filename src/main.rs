// Sous Windows l'exe est une application « fenêtre » : un double-clic n'ouvre pas de console.
// En ligne de commande, on se rattache à la console du terminal parent (voir `rattacher_console`).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod client;
mod config;
mod core;
mod data;
mod indicators;
mod ipc;
mod protocole;
mod serveurs;
mod ui;

use crate::config::{
    ConfigurationApplication, ConfigurationStrategie, Parametrages, ReglageConfirmation,
};
use crate::core::detection::{AnalyseBougie, analyser};
use crate::core::messages::{AlertePaire, message_generale, message_paire};
use crate::core::modeles::Bougie;
use crate::core::modeles::{DirectionAlerte, TypePaire};
use crate::core::niveaux::{EtatAlertes, NiveauAlerte, NiveauPaire};
use crate::core::portefeuille::{self, JeuSimule, SerieSimulee};
use crate::core::rapport::{self, CollecteRapport, PointRapport};
use crate::core::synthetiques::{combiner, construire_historique, reconstruire_par_produit};
use crate::data::rest::{telecharger_bougies_periode, telecharger_plage_bougies};
use crate::data::simulation::{generer_historique_fictif, simuler_flux_temps_reel};
use crate::data::sources::{
    Agregateur, BougieSourcee, ExigencesSources, Fournisseur, agreger_historique, duree_unite,
};
use crate::data::telegram::{
    ConfigurationTelegram as ConfigurationCanalTelegram, NotificateurTelegram, TypeNotification,
};
use crate::data::websocket::ecouter_flux_temps_reel;
use crate::ui::{CommandeMoteur, ModeExecution, NotificationMoteur, SignalVisuel};

use chrono::{Local, NaiveDate};
use clap::{Parser, ValueEnum};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use tracing::{Level, error, info, warn};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Nombre de bougies antérieures au début d'un test, nécessaires pour amorcer EMA 200 et ADX.
const BOUGIES_PRECHAUFFAGE: usize = 200;
const HISTORIQUE_MAX: usize = 300;

/// Mode d'exécution choisi en ligne de commande (avec `--console`).
#[derive(Clone, Copy, ValueEnum)]
enum ModeCli {
    TempsReel,
    Simulation,
    Periode,
    Fichier,
}

/// Détecteur de tendances crypto : serveur en console ou interface connectée à un serveur.
#[derive(Parser)]
#[command(version, about)]
struct Arguments {
    /// Lance une analyse en console sans serveur (mode historique).
    #[arg(long)]
    console: bool,
    /// Lance le moteur et l'IHM ensemble ; fermer l'IHM arrête aussi le moteur.
    #[arg(long, conflicts_with_all = ["console", "serve", "connect"])]
    local: bool,
    /// Lance le moteur comme serveur réseau contrôlable par l'IHM.
    #[arg(long, conflicts_with_all = ["console", "connect"])]
    serve: bool,
    /// Adresse d'écoute du serveur (défaut : 0.0.0.0:8765).
    #[arg(long, requires = "serve")]
    listen: Option<SocketAddr>,
    /// Adresse du moteur auquel connecter l'IHM : IP:PORT ou nom (défaut : dernier serveur
    /// de .predict_connect, sinon 127.0.0.1:8765). Modifiable ensuite dans l'IHM.
    #[arg(long, conflicts_with = "console", value_parser = serveurs::normaliser_adresse)]
    connect: Option<String>,
    /// Mode d'exécution en console
    #[arg(long, value_enum, default_value = "temps-reel", requires = "console")]
    mode: ModeCli,
    /// Date de début AAAA-MM-JJ (mode periode)
    #[arg(long, requires = "console")]
    debut: Option<String>,
    /// Date de fin AAAA-MM-JJ incluse (mode periode)
    #[arg(long, requires = "console")]
    fin: Option<String>,
    /// Fichier JSON de bougies (mode fichier)
    #[arg(long, requires = "console")]
    fichier: Option<String>,
    /// Fichier de configuration (défaut : config.toml du dossier courant ou de l'exe, sinon valeurs intégrées)
    #[arg(long)]
    config: Option<PathBuf>,
}

/// Recherche `config.toml` dans le dossier courant, celui de l'exécutable et leurs parents.
///
/// Sortie : premier chemin existant, ou `None` si aucun fichier n'est trouvé.
fn chercher_config() -> Option<PathBuf> {
    let mut dossiers = vec![std::env::current_dir().ok()?];
    if let Ok(exe) = std::env::current_exe() {
        dossiers.extend(exe.ancestors().skip(1).take(4).map(PathBuf::from));
    }
    dossiers
        .into_iter()
        .map(|d| d.join("config.toml"))
        .find(|c| c.is_file())
}

/// Charge la configuration explicitement demandée, découverte sur disque ou intégrée.
///
/// Entrée : chemin optionnel fourni en ligne de commande.
/// Sortie : configuration validée ou erreur de lecture, de parsing ou de validation.
fn charger_configuration(
    demandee: Option<&PathBuf>,
) -> Result<ConfigurationApplication, Box<dyn std::error::Error>> {
    let (mut config, dossier) = match chemin_configuration(demandee) {
        Some(chemin) => {
            info!("Configuration : {}", chemin.display());
            let dossier = chemin
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            (ConfigurationApplication::charger_config(&chemin)?, dossier)
        }
        None => {
            info!("config.toml introuvable : configuration intégrée utilisée");
            (
                ConfigurationApplication::depuis_toml(include_str!("../config.toml"))?,
                std::env::current_dir()?,
            )
        }
    };
    // Jeton Telegram hors dépôt : variables d'environnement ou .telegram.toml.
    config.appliquer_secrets_telegram(&dossier)?;
    Ok(config)
}

/// Détermine le fichier de configuration utilisé (demandé ou découvert sur disque).
///
/// Entrée : chemin optionnel fourni en ligne de commande.
/// Sortie : chemin du `config.toml`, ou `None` si la configuration intégrée est utilisée.
fn chemin_configuration(demandee: Option<&PathBuf>) -> Option<PathBuf> {
    demandee.cloned().or_else(chercher_config)
}

/// Détermine le chemin du fichier de sauvegarde des paramétrages.
///
/// Entrée : chemin optionnel de la configuration.
/// Sortie : chemin `parametres.toml` placé à côté de la configuration, ou dans le dossier courant.
fn chemin_parametrages(demandee: Option<&PathBuf>) -> PathBuf {
    chemin_configuration(demandee)
        .and_then(|c| c.parent().map(|p| p.join("parametres.toml")))
        .unwrap_or_else(|| PathBuf::from("parametres.toml"))
}

/// Charge les paramétrages sauvegardés ou utilise ceux de la configuration principale.
///
/// Entrées : configuration validée et chemin de sauvegarde.
/// Sortie : paramétrages sauvegardés s'ils sont lisibles, sinon ceux de `config.toml`.
fn charger_parametrages(
    config: &ConfigurationApplication,
    chemin: &std::path::Path,
) -> Parametrages {
    if chemin.is_file() {
        match Parametrages::charger(chemin) {
            Ok(p) => {
                info!("Paramétrages chargés : {}", chemin.display());
                p
            }
            Err(erreur) => {
                error!("Sauvegarde ignorée : {erreur}");
                config.parametrages()
            }
        }
    } else {
        config.parametrages()
    }
}

fn configuration_telegram(config: &ConfigurationApplication) -> Option<ConfigurationCanalTelegram> {
    let jeton_bot = config.telegram.jeton_bot.trim();
    let identifiant_chat = config.telegram.identifiant_chat.trim();
    if jeton_bot.is_empty() || identifiant_chat.is_empty() {
        return None;
    }
    Some(ConfigurationCanalTelegram::depuis_identifiants(
        jeton_bot.to_owned(),
        identifiant_chat.to_owned(),
    ))
}

/// Rattache le processus à la console du terminal qui l'a lancé, pour que `println!`, les logs
/// et `--help` s'affichent malgré le sous-système « windows ».
///
/// Entrée : aucune.
/// Sortie : rattache les flux de sortie du processus à la console parente si disponible.
#[cfg(windows)]
fn rattacher_console() {
    use std::os::windows::io::AsRawHandle;

    unsafe extern "system" {
        fn AttachConsole(id_processus: u32) -> i32;
        fn GetStdHandle(identifiant: u32) -> *mut std::ffi::c_void;
        fn SetStdHandle(identifiant: u32, handle: *mut std::ffi::c_void) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;

    // SAFETY: appels Win32 simples ; les handles ouverts sont conservés (`forget`) pour toute la vie du processus.
    unsafe {
        // Sortie déjà redirigée (pipe, fichier) : on la laisse telle quelle.
        let deja_valide = |h: *mut std::ffi::c_void| !h.is_null() && h as isize != -1;
        let sortie_redirigee = deja_valide(GetStdHandle(STD_OUTPUT_HANDLE));
        let erreur_redirigee = deja_valide(GetStdHandle(STD_ERROR_HANDLE));

        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        if sortie_redirigee && erreur_redirigee {
            return;
        }
        if let Ok(console) = std::fs::OpenOptions::new().write(true).open("CONOUT$") {
            if !sortie_redirigee {
                SetStdHandle(STD_OUTPUT_HANDLE, console.as_raw_handle().cast());
            }
            if !erreur_redirigee {
                SetStdHandle(STD_ERROR_HANDLE, console.as_raw_handle().cast());
            }
            std::mem::forget(console);
        }
    }
}

#[cfg(not(windows))]
/// Point d'entrée sans effet sur les plateformes autres que Windows.
///
/// Entrée : aucune.
/// Sortie : aucune.
fn rattacher_console() {}

/// Démarre l'application et affiche les erreurs fatales selon le mode de lancement.
///
/// Entrée : arguments du processus lus depuis l'environnement.
/// Sortie : aucune; quitte avec un code non nul si l'initialisation échoue.
fn main() {
    let avec_arguments = std::env::args_os().len() > 1;
    // Sans argument (double-clic) : interface graphique sans console.
    if avec_arguments {
        rattacher_console();
    }
    if let Err(erreur) = executer(avec_arguments) {
        eprintln!("Erreur : {erreur}");
        // Sans console, l'erreur serait invisible : on l'affiche dans une boîte de dialogue.
        if !avec_arguments {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("Crypto Trend Detector H24")
                .set_description(erreur.to_string())
                .show();
        }
        std::process::exit(1);
    }
}

/// Initialise les journaux, charge la configuration et lance le mode demandé.
///
/// Entrée : indique si le processus a été lancé avec des arguments.
/// Sortie : `Ok(())` à l'arrêt normal ou erreur de configuration, réseau, IHM ou runtime.
fn executer(_avec_arguments: bool) -> Result<(), Box<dyn std::error::Error>> {
    let arguments = Arguments::parse();

    // Charger la configuration avant les journaux pour appliquer leur rétention.
    let config = charger_configuration(arguments.config.as_ref())?;

    // 1. Initialisation des journaux (logs)
    let appender_messages = tracing_appender::rolling::RollingFileAppender::builder()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("predict")
        .filename_suffix("log")
        .max_log_files(config.journaux.jours_retention)
        .build(".")?;
    let (fichier_messages, _garde_messages) = tracing_appender::non_blocking(appender_messages);
    let appender_erreurs = tracing_appender::rolling::RollingFileAppender::builder()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("predict-erreur")
        .filename_suffix("log")
        .max_log_files(config.journaux.jours_retention)
        .build(".")?;
    let (fichier_erreurs, _garde_erreurs) = tracing_appender::non_blocking(appender_erreurs);
    let couche_messages = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(std::io::stdout.and(fichier_messages))
        .with_filter(filter_fn(|metadata| *metadata.level() == Level::INFO));
    let couche_erreurs = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(std::io::stderr.and(fichier_erreurs))
        .with_filter(filter_fn(|metadata| {
            matches!(*metadata.level(), Level::WARN | Level::ERROR)
        }));
    tracing_subscriber::registry()
        .with(couche_messages)
        .with(couche_erreurs)
        .try_init()?;

    info!("Démarrage du Détecteur Crypto H24...");

    // 2. Paramètres et démarrage
    info!("Paires surveillées : {:?}", config.paires.symboles);
    if config.telegram.jeton_bot.trim().is_empty() {
        info!("Configuration Telegram : désactivée");
    } else {
        info!(
            "Configuration Telegram : activée (bot_token=[masqué], chat_id={})",
            config.telegram.identifiant_chat.trim()
        );
    }
    crate::data::reseau::definir_proxy(config.reseau.proxy.clone());

    let chemin_parametrages = chemin_parametrages(arguments.config.as_ref());
    let parametrages = charger_parametrages(&config, &chemin_parametrages);
    let runtime = tokio::runtime::Runtime::new()?;
    let notificateur_telegram = if arguments.local || arguments.console || arguments.serve {
        let _runtime_guard = runtime.enter();
        configuration_telegram(&config).map(|canal| canal.demarrer(config.telegram.notifications))
    } else {
        None
    };

    let intervalle_ihm = Duration::from_millis(config.ihm.intervalle_actualisation_ms);

    if arguments.local {
        // Moteur et IHM dans le même processus : l'IHM passe par un serveur interne
        // sur 127.0.0.1, avec le même protocole qu'à distance.
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let adresse = listener.local_addr()?.to_string();
        let (tx_ui, rx_ui) = mpsc::channel::<SignalVisuel>(256);
        let (tx_commandes, rx_commandes) = mpsc::unbounded_channel::<CommandeMoteur>();
        let (tx_statut, rx_statut) = mpsc::unbounded_channel::<(u64, NotificationMoteur)>();
        tx_commandes.send(demarrage_initial(&config, &parametrages))?;
        let initial = etat_initial(&config, &parametrages);
        runtime.spawn(moteur(
            Arc::new(config.clone()),
            tx_ui,
            tx_statut,
            rx_commandes,
            notificateur_telegram.clone(),
            Some(chemin_parametrages),
        ));
        let _garde = runtime.enter();
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let options = ipc::OptionsServeur {
            intervalle_ihm,
            notificateur: notificateur_telegram.clone(),
            // IHM dans le même processus : sa présence n'est pas notifiée.
            presence_ihm: false,
            chemin_config: chemin_configuration(arguments.config.as_ref()),
            console: false,
        };
        runtime.spawn(async move {
            let resultat = ipc::servir(
                listener,
                initial,
                tx_commandes,
                rx_ui,
                rx_statut,
                options,
                std::future::pending(),
            )
            .await;
            if let Err(erreur) = resultat {
                error!("Serveur interne arrêté : {erreur}");
            }
        });
        let adresse_partagee = Arc::new(std::sync::Mutex::new(adresse.clone()));
        let resultat = lancer_ihm(
            &config,
            parametrages,
            adresse_partagee.clone(),
            Some(adresse.clone()),
            intervalle_ihm,
        );
        // Si l'IHM est passée sur un moteur distant, lui annoncer la fermeture.
        let derniere = adresse_partagee
            .lock()
            .map(|a| a.clone())
            .unwrap_or_default();
        if derniere != adresse {
            client::annoncer_fermeture(&runtime, &derniere);
        }
        notifier_arret_moteur(&runtime, notificateur_telegram.as_ref());
        runtime.shutdown_background();
        resultat?;
        return Ok(());
    }

    if arguments.console {
        let (tx_ui, rx_ui) = mpsc::channel::<SignalVisuel>(256);
        let (tx_commandes, rx_commandes) = mpsc::unbounded_channel::<CommandeMoteur>();
        let (tx_statut, rx_statut) = mpsc::unbounded_channel::<(u64, NotificationMoteur)>();
        let (mode, date_debut, date_fin, chemin_fichier) = parametres_console(&arguments)?;
        tx_commandes.send(CommandeMoteur::Demarrer {
            generation: 0,
            mode,
            date_debut,
            date_fin,
            chemin_fichier,
            symboles_test: config.paires.toutes(),
            parametrages,
            fournisseurs: config.sources_donnees.fournisseurs.clone(),
        })?;
        runtime.spawn(moteur(
            Arc::new(config),
            tx_ui,
            tx_statut,
            rx_commandes,
            notificateur_telegram.clone(),
            None,
        ));
        let resultat = runtime.block_on(boucle_console(mode, rx_ui, rx_statut));
        drop(tx_commandes);
        notifier_arret_moteur(&runtime, notificateur_telegram.as_ref());
        runtime.shutdown_background();
        return resultat.map_err(|erreur| std::io::Error::other(erreur.to_string()).into());
    }

    if arguments.serve {
        let adresse = arguments
            .listen
            .unwrap_or_else(|| "0.0.0.0:8765".parse().expect("Adresse par défaut valide"));
        let listener = std::net::TcpListener::bind(adresse)?;
        listener.set_nonblocking(true)?;
        let (tx_ui, rx_ui) = mpsc::channel::<SignalVisuel>(256);
        let (tx_commandes, rx_commandes) = mpsc::unbounded_channel::<CommandeMoteur>();
        let (tx_statut, rx_statut) = mpsc::unbounded_channel::<(u64, NotificationMoteur)>();
        tx_commandes.send(demarrage_initial(&config, &parametrages))?;
        let initial = etat_initial(&config, &parametrages);
        let resultat = runtime.block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener)?;
            runtime.spawn(moteur(
                Arc::new(config),
                tx_ui,
                tx_statut,
                rx_commandes,
                notificateur_telegram.clone(),
                Some(chemin_parametrages),
            ));
            ipc::servir(
                listener,
                initial,
                tx_commandes,
                rx_ui,
                rx_statut,
                ipc::OptionsServeur {
                    intervalle_ihm,
                    notificateur: notificateur_telegram.clone(),
                    presence_ihm: true,
                    chemin_config: chemin_configuration(arguments.config.as_ref()),
                    console: true,
                },
                async {
                    let _ = tokio::signal::ctrl_c().await;
                },
            )
            .await
        });
        notifier_arret_moteur(&runtime, notificateur_telegram.as_ref());
        runtime.shutdown_background();
        return resultat.map_err(|erreur| std::io::Error::other(erreur.to_string()).into());
    }

    let adresse = arguments.connect.unwrap_or_else(|| {
        serveurs::ServeursConnus::charger(&serveurs::chemin_fichier())
            .serveur_lancement()
            .map(str::to_string)
            .unwrap_or_else(|| format!("127.0.0.1:{}", serveurs::PORT_DEFAUT))
    });
    let adresse = Arc::new(std::sync::Mutex::new(adresse));
    let resultat = lancer_ihm(&config, parametrages, adresse.clone(), None, intervalle_ihm);
    // Annonce la fermeture au moteur choisi en dernier dans l'IHM.
    let derniere = adresse.lock().map(|a| a.clone()).unwrap_or_default();
    client::annoncer_fermeture(&runtime, &derniere);
    runtime.shutdown_background();
    resultat?;
    Ok(())
}

/// Commande de démarrage du moteur au lancement : temps réel, génération 0.
fn demarrage_initial(
    config: &ConfigurationApplication,
    parametrages: &Parametrages,
) -> CommandeMoteur {
    CommandeMoteur::Demarrer {
        generation: 0,
        mode: ModeExecution::TempsReel,
        date_debut: String::new(),
        date_fin: String::new(),
        chemin_fichier: String::new(),
        symboles_test: config.paires.toutes(),
        parametrages: parametrages.clone(),
        fournisseurs: config.sources_donnees.fournisseurs.clone(),
    }
}

/// État de départ du serveur, cohérent avec `demarrage_initial`.
fn etat_initial(
    config: &ConfigurationApplication,
    parametrages: &Parametrages,
) -> ipc::EtatInitial {
    ipc::EtatInitial {
        symboles: config.paires.toutes(),
        parametrages: parametrages.clone(),
        fournisseurs: config.sources_donnees.fournisseurs.clone(),
        mode: ModeExecution::TempsReel,
        notifications: config.telegram.notifications,
        telegram_configure: configuration_telegram(config).is_some(),
    }
}

/// Ouvre la fenêtre de l'IHM, reliée au moteur par le thread réseau.
///
/// Entrées : configuration locale (réglages affichés en attendant le moteur), adresse du
/// moteur (partagée : l'IHM peut en changer), adresse du serveur interne en mode `--local`
/// et intervalle de lecture.
/// Sortie : `Ok(())` à la fermeture de la fenêtre, ou erreur d'eframe.
fn lancer_ihm(
    config: &ConfigurationApplication,
    parametrages: Parametrages,
    adresse: Arc<std::sync::Mutex<String>>,
    adresse_interne: Option<String>,
    intervalle: Duration,
) -> Result<(), eframe::Error> {
    let fournisseurs = config.sources_donnees.fournisseurs.clone();
    let symboles = config.paires.toutes();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([360.0, 420.0]),
        ..Default::default()
    };
    info!(
        "IHM : moteur attendu sur {}",
        adresse.lock().map(|a| a.clone()).unwrap_or_default()
    );
    eframe::run_native(
        "Crypto Trend Detector H24",
        options,
        Box::new(move |contexte| {
            let connexion = ui::ConnexionIhm {
                adresse,
                intervalle,
                contexte: contexte.egui_ctx.clone(),
                adresse_interne,
            };
            Ok(Box::new(ui::ApplicationCryptobot::new(
                parametrages,
                fournisseurs,
                symboles,
                connexion,
            )))
        }),
    )
}

fn notifier_arret_moteur(
    runtime: &tokio::runtime::Runtime,
    notificateur: Option<&NotificateurTelegram>,
) {
    let Some(notificateur) = notificateur else {
        return;
    };
    runtime.block_on(async {
        if let Err(erreur) = notificateur
            .notifier(TypeNotification::Arret, "🛑 Moteur arrêté.".into())
            .await
        {
            error!("Impossible d'ajouter la notification d'arrêt Telegram : {erreur}");
            return;
        }
        if let Err(erreur) = notificateur.attendre_envoi().await {
            error!("Impossible d'attendre l'envoi de la notification d'arrêt Telegram : {erreur}");
        }
    });
}

/// Convertit les options de mode de la ligne de commande en paramètres console.
///
/// Entrée : arguments analysés par Clap.
/// Sortie : mode d'exécution et paramètres dates/fichier, ou erreur si une option requise manque.
fn parametres_console(
    arguments: &Arguments,
) -> Result<(ModeExecution, String, String, String), String> {
    let mut debut = String::new();
    let mut fin = String::new();
    let mut fichier = String::new();
    let mode = match arguments.mode {
        ModeCli::TempsReel => ModeExecution::TempsReel,
        ModeCli::Simulation => ModeExecution::Simulation,
        ModeCli::Periode => {
            debut = arguments
                .debut
                .clone()
                .ok_or("--debut est requis avec --mode periode")?;
            fin = arguments
                .fin
                .clone()
                .ok_or("--fin est requis avec --mode periode")?;
            ModeExecution::BacktestPeriode
        }
        ModeCli::Fichier => {
            fichier = arguments
                .fichier
                .clone()
                .ok_or("--fichier est requis avec --mode fichier")?;
            ModeExecution::BacktestFichier
        }
    };
    Ok((mode, debut, fin, fichier))
}

/// Affiche statuts et alertes jusqu'à la fin du test, une erreur ou Ctrl+C.
///
/// Entrées : mode d'exécution et récepteurs des signaux visuels et notifications du moteur.
/// Sortie : `Ok(())` à l'arrêt normal ou à Ctrl+C, erreur si le moteur échoue.
async fn boucle_console(
    mode: ModeExecution,
    mut rx_signaux: mpsc::Receiver<SignalVisuel>,
    mut rx_statut: mpsc::UnboundedReceiver<(u64, NotificationMoteur)>,
) -> Result<(), String> {
    let rejeu = matches!(
        mode,
        ModeExecution::BacktestPeriode | ModeExecution::BacktestFichier
    );
    loop {
        tokio::select! {
            signal = rx_signaux.recv() => {
                let Some(s) = signal else { return Ok(()) };
                if rejeu && s.nouvelle_alerte {
                    let signaux: Vec<&str> =
                        s.signaux_detection.iter().map(|d| d.signal.libelle()).collect();
                    println!(
                        "[{}] {} {} {} | Prix: {:.2} | ADX: {:.1} | RSI: {} | Signaux: {} | SCORE: {}/100",
                        s.horodatage,
                        s.niveau.icone(s.direction_alerte),
                        s.symbole,
                        s.niveau.libelle(s.direction_alerte),
                        s.prix,
                        s.adx,
                        s.rsi.map_or("—".to_string(), |r| format!("{r:.1}")),
                        if signaux.is_empty() { "—".to_string() } else { signaux.join(", ") },
                        s.score
                    );
                }
            }
            notification = rx_statut.recv() => {
                let Some((_, notification)) = notification else { return Ok(()) };
                match notification {
                    NotificationMoteur::Statut(texte) => {
                        println!("{texte}");
                        if texte.starts_with('✅') {
                            return Ok(());
                        }
                    }
                    NotificationMoteur::Info(texte) => println!("{texte}"),
                    NotificationMoteur::Erreur(texte) => eprintln!("Erreur de source : {texte}"),
                    NotificationMoteur::Echec(texte) => {
                        eprintln!("Erreur : {texte}");
                        return Err(texte);
                    }
                }
            }
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

/// Ressources partagées par une session d'analyse (un mode, une génération).
struct Contexte {
    config: Arc<ConfigurationApplication>,
    tx_ui: mpsc::Sender<SignalVisuel>,
    tx_statut: mpsc::UnboundedSender<(u64, NotificationMoteur)>,
    generation: u64,
    parametrages: Parametrages,
    fournisseurs: Vec<Fournisseur>,
    notificateur: Option<NotificateurTelegram>,
    /// Niveaux d'alerte de chaque paire et vigilance générale.
    alertes: Mutex<EtatAlertes>,
    /// Plateformes qui fournissent chaque paire réelle en temps réel (pour l'IHM).
    sources_paires: std::sync::Mutex<HashMap<String, Vec<String>>>,
    /// Dernière bougie reçue (ouverte ou clôturée) de chaque paire réelle, pour calculer les
    /// paires synthétiques.
    courantes: Mutex<HashMap<String, Bougie>>,
    /// Niveaux collectés pendant un rejeu, pour le rapport (backtests seulement).
    rapport: Option<Mutex<CollecteRapport>>,
}

type Historiques = HashMap<String, Vec<Bougie>>;

/// Exécute une session à la fois et remplace la précédente à chaque démarrage ou arrêt demandé.
///
/// Entrées : configuration, canaux de sortie, récepteur des commandes, notificateur et chemin
/// de sauvegarde des paramétrages (`None` : sauvegarde indisponible).
/// Sortie : tourne jusqu'à fermeture du canal de commandes; les erreurs de session sont notifiées.
async fn moteur(
    config: Arc<ConfigurationApplication>,
    tx_ui: mpsc::Sender<SignalVisuel>,
    tx_statut: mpsc::UnboundedSender<(u64, NotificationMoteur)>,
    mut rx_commandes: mpsc::UnboundedReceiver<CommandeMoteur>,
    notificateur: Option<NotificateurTelegram>,
    chemin_parametrages: Option<PathBuf>,
) {
    let mut session: Option<JoinHandle<()>> = None;
    let mut generation_courante = 0;

    while let Some(commande) = rx_commandes.recv().await {
        // La sauvegarde n'interrompt pas la session en cours.
        if let CommandeMoteur::SauvegarderParametrages { parametrages } = &commande {
            let notification =
                sauvegarder_parametrages(parametrages, chemin_parametrages.as_deref());
            let _ = tx_statut.send((generation_courante, notification));
            continue;
        }

        if let Some(ancienne) = session.take() {
            ancienne.abort();
        }
        if let CommandeMoteur::Arreter { generation, .. } = &commande {
            generation_courante = *generation;
        }

        let CommandeMoteur::Demarrer {
            generation,
            mode,
            date_debut,
            date_fin,
            chemin_fichier,
            symboles_test,
            parametrages,
            fournisseurs,
        } = commande
        else {
            continue;
        };
        generation_courante = generation;

        if let Some(notificateur) = &notificateur
            && let Err(erreur) = notificateur
                .notifier(
                    TypeNotification::Demarrage,
                    format!("🚀 Moteur démarré\nMode : {}", libelle_mode(mode)),
                )
                .await
        {
            error!("Impossible d'envoyer la notification de démarrage : {erreur}");
        }

        let ctx = Contexte {
            config: Arc::clone(&config),
            tx_ui: tx_ui.clone(),
            tx_statut: tx_statut.clone(),
            generation,
            parametrages,
            fournisseurs,
            notificateur: if matches!(mode, ModeExecution::TempsReel) {
                notificateur.clone()
            } else {
                None
            },
            alertes: Mutex::new(EtatAlertes::default()),
            sources_paires: std::sync::Mutex::new(HashMap::new()),
            courantes: Mutex::new(HashMap::new()),
            rapport: matches!(
                mode,
                ModeExecution::BacktestPeriode | ModeExecution::BacktestFichier
            )
            .then(|| Mutex::new(CollecteRapport::default())),
        };
        session = Some(tokio::spawn(async move {
            let resultat = match mode {
                ModeExecution::TempsReel => ctx.temps_reel().await,
                ModeExecution::Simulation => ctx.simulation().await,
                ModeExecution::BacktestPeriode => {
                    ctx.test_periode(&date_debut, &date_fin, &symboles_test)
                        .await
                }
                ModeExecution::BacktestFichier => {
                    ctx.test_fichier(&chemin_fichier, &symboles_test).await
                }
            };
            if let Err(erreur) = resultat {
                error!("{erreur}");
                ctx.echec(erreur);
            }
        }));
    }
}

/// Écrit les paramétrages sur disque et prépare le message de résultat pour l'IHM.
///
/// Entrées : paramétrages à écrire et chemin de sauvegarde éventuel.
/// Sortie : statut de réussite, ou erreur si le chemin manque ou si l'écriture échoue.
fn sauvegarder_parametrages(
    parametrages: &Parametrages,
    chemin: Option<&std::path::Path>,
) -> NotificationMoteur {
    let Some(chemin) = chemin else {
        return NotificationMoteur::Erreur(
            "Sauvegarde des paramétrages indisponible dans ce mode".to_string(),
        );
    };
    match parametrages.sauvegarder(chemin) {
        Ok(()) => {
            info!("Paramétrages sauvegardés : {}", chemin.display());
            NotificationMoteur::Info(format!(
                "💾 Paramétrages sauvegardés : {}",
                chemin.display()
            ))
        }
        Err(erreur) => {
            let message = format!("Sauvegarde des paramétrages impossible : {erreur}");
            error!("{message}");
            NotificationMoteur::Erreur(message)
        }
    }
}

impl Contexte {
    /// Envoie une notification de statut associée à la génération courante.
    ///
    /// Entrée : texte du statut.
    /// Sortie : envoie la notification si le récepteur est encore ouvert.
    fn statut(&self, texte: impl Into<String>) {
        let _ = self
            .tx_statut
            .send((self.generation, NotificationMoteur::Statut(texte.into())));
    }

    /// Envoie une notification d'erreur de source associée à la génération courante.
    ///
    /// Entrée : texte de l'erreur.
    /// Sortie : envoie la notification si le récepteur est encore ouvert.
    fn erreur(&self, texte: impl Into<String>) {
        let _ = self
            .tx_statut
            .send((self.generation, NotificationMoteur::Erreur(texte.into())));
    }

    /// Envoie une notification d'échec de session associée à la génération courante.
    ///
    /// Entrée : texte de l'échec.
    /// Sortie : envoie la notification si le récepteur est encore ouvert.
    fn echec(&self, texte: impl Into<String>) {
        let _ = self
            .tx_statut
            .send((self.generation, NotificationMoteur::Echec(texte.into())));
    }

    /// Retourne le délai entre les requêtes réseau configuré pour cette session.
    ///
    /// Sortie : délai en millisecondes enveloppé dans `Some`.
    fn delai_reseau(&self) -> Option<Duration> {
        Some(Duration::from_millis(
            self.config.reseau.delai_limitation_debit_ms,
        ))
    }

    /// Charge, agrège puis écoute les bougies des fournisseurs sélectionnés.
    ///
    /// Chaque paire n'est demandée qu'aux plateformes qui la cotent (`[pairs.sources]`) et
    /// exige son propre nombre de sources concordantes (`[pairs.sources_min]`).
    ///
    /// Entrées : configuration et paramétrages de la session, ainsi que ses canaux de sortie.
    /// Sortie : `Ok(())` à l'arrêt normal ou `Err` si l'historique de préchauffage est insuffisant.
    async fn temps_reel(&self) -> Result<(), String> {
        let symboles = &self.config.paires.symboles;
        let fournisseurs = &self.fournisseurs;

        let mut exigences = ExigencesSources::uniformes(fournisseurs);
        let mut fournisseurs_par_paire: HashMap<String, Vec<Fournisseur>> = HashMap::new();
        for symbole in symboles {
            let choisis = self.config.paires.fournisseurs_de(symbole, fournisseurs);
            if choisis.is_empty() {
                let possibles = self
                    .config
                    .paires
                    .sources
                    .get(symbole)
                    .map(|f| f.iter().map(|f| f.libelle()).collect::<Vec<_>>().join(", "))
                    .unwrap_or_default();
                return Err(format!(
                    "Aucune plateforme cochée ne fournit {symbole} : cochez {possibles}."
                ));
            }
            exigences.definir(
                symbole,
                &choisis,
                self.config.paires.sources_min_de(symbole),
            );
            fournisseurs_par_paire.insert(symbole.to_uppercase(), choisis);
        }
        if let Ok(mut sources) = self.sources_paires.lock() {
            *sources = fournisseurs_par_paire
                .iter()
                .map(|(s, f)| {
                    (
                        s.clone(),
                        f.iter().map(|f| f.libelle().to_string()).collect(),
                    )
                })
                .collect();
        }

        self.statut("Téléchargement de l'historique multi-sources...");
        let mut bougies_sources = Vec::new();
        let mut erreurs_sources = Vec::new();
        for symbole in symboles {
            let unite = &self.parametrages.resoudre(symbole).unite_temps;
            for fournisseur in &fournisseurs_par_paire[&symbole.to_uppercase()] {
                info!(
                    "Téléchargement de l'historique {} pour {}...",
                    fournisseur.libelle(),
                    symbole
                );
                let delai = self.delai_reseau().unwrap_or_default();
                let resultat = match fournisseur {
                    Fournisseur::Binance => {
                        telecharger_bougies_periode(
                            symbole,
                            unite,
                            None,
                            None,
                            BOUGIES_PRECHAUFFAGE + 1,
                            self.delai_reseau(),
                        )
                        .await
                    }
                    Fournisseur::Kraken => {
                        crate::data::kraken::telecharger_historique(
                            symbole,
                            unite,
                            BOUGIES_PRECHAUFFAGE,
                            delai,
                        )
                        .await
                    }
                    Fournisseur::Coinbase => {
                        crate::data::coinbase::telecharger_historique(
                            symbole,
                            unite,
                            BOUGIES_PRECHAUFFAGE,
                            delai,
                        )
                        .await
                    }
                };
                match resultat {
                    Ok(bougies) => {
                        bougies_sources.extend(bougies.into_iter().map(|bougie| BougieSourcee {
                            fournisseur: *fournisseur,
                            bougie,
                        }))
                    }
                    Err(erreur) => {
                        let message = format!(
                            "Historique {} indisponible pour {symbole} : {erreur}",
                            fournisseur.libelle()
                        );
                        warn!("{message}");
                        self.erreur(message.clone());
                        erreurs_sources.push(message);
                    }
                }
            }
        }

        let bougies_initiales: Vec<_> = bougies_sources
            .iter()
            .filter(|bougie| !bougie.bougie.cloturee)
            .cloned()
            .collect();
        let bougies_agregees = agreger_historique(bougies_sources, &exigences);
        let mut historiques = Historiques::new();
        for symbole in symboles {
            let mut bougies: Vec<_> = bougies_agregees
                .iter()
                .filter(|bougie| bougie.symbole.eq_ignore_ascii_case(symbole))
                .cloned()
                .collect();
            if bougies.len() < BOUGIES_PRECHAUFFAGE {
                let mut message = format!(
                    "Historique multi-sources insuffisant pour {symbole} : {} bougies agrégées sur {BOUGIES_PRECHAUFFAGE} requises",
                    bougies.len()
                );
                if !erreurs_sources.is_empty() {
                    message.push_str(&format!("; erreurs : {}", erreurs_sources.join(" | ")));
                }
                return Err(message);
            }
            bougies.drain(..bougies.len() - BOUGIES_PRECHAUFFAGE);
            historiques.insert(symbole.to_uppercase(), bougies);
        }
        self.ajouter_synthetiques(&mut historiques, None);

        self.amorcer(&historiques).await;
        if !self.publier_dernieres(&historiques).await {
            return Ok(());
        }
        let libelles = fournisseurs
            .iter()
            .map(|fournisseur| fournisseur.libelle())
            .collect::<Vec<_>>()
            .join(", ");
        self.statut(format!("🔴 Flux en direct : {libelles}"));
        info!("Flux multi-sources lancé. Traitement en temps réel activé...");

        let (tx_bougies, rx_bougies) = mpsc::channel::<BougieSourcee>(500);
        let mut flux = tokio::task::JoinSet::new();
        for (unite, groupe) in self.parametrages.par_unite(symboles) {
            for fournisseur in fournisseurs {
                // Chaque plateforme n'est interrogée que pour les paires qu'elle cote.
                let groupe: Vec<String> = groupe
                    .iter()
                    .filter(|s| fournisseurs_par_paire[&s.to_uppercase()].contains(fournisseur))
                    .cloned()
                    .collect();
                if groupe.is_empty() {
                    continue;
                }
                match fournisseur {
                    Fournisseur::Binance => {
                        let (tx_binance, mut rx_binance) = mpsc::channel::<Bougie>(100);
                        let tx = tx_bougies.clone();
                        let groupe_ecoute = groupe.clone();
                        let unite_ecoute = unite.clone();
                        flux.spawn(async move {
                            ecouter_flux_temps_reel(&groupe_ecoute, &unite_ecoute, tx_binance).await
                        });
                        flux.spawn(async move {
                            while let Some(bougie) = rx_binance.recv().await {
                                if tx
                                    .send(BougieSourcee {
                                        fournisseur: Fournisseur::Binance,
                                        bougie,
                                    })
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        });
                    }
                    Fournisseur::Kraken => {
                        let tx = tx_bougies.clone();
                        let unite = unite.clone();
                        flux.spawn(async move {
                            crate::data::kraken::ecouter_flux_temps_reel(&groupe, &unite, tx).await
                        });
                    }
                    Fournisseur::Coinbase => {
                        let tx = tx_bougies.clone();
                        let unite = unite.clone();
                        flux.spawn(async move {
                            crate::data::coinbase::ecouter_flux_temps_reel(&groupe, &unite, tx)
                                .await
                        });
                    }
                }
            }
        }
        drop(tx_bougies);
        tokio::select! {
            _ = flux.join_all() => {}
            _ = self.traiter_flux_agrege(&mut historiques, rx_bougies, exigences, bougies_initiales) => {}
        }
        Ok(())
    }

    /// Agrège les mises à jour reçues et les transmet à l'analyse du moteur.
    ///
    /// Entrées : historiques à compléter, canal multi-sources, exigences de sources et bougies
    /// initiales à intégrer.
    /// Sortie : se termine lorsque le canal est fermé ou que l'envoi à l'IHM échoue.
    async fn traiter_flux_agrege(
        &self,
        historiques: &mut Historiques,
        mut rx: mpsc::Receiver<BougieSourcee>,
        exigences: ExigencesSources,
        bougies_initiales: Vec<BougieSourcee>,
    ) {
        let mut agregateur = Agregateur::nouveau(exigences, Duration::from_secs(5));
        for bougie_sourcee in bougies_initiales {
            if let Some(bougie) = agregateur.recevoir(bougie_sourcee)
                && self
                    .traiter_bougie(historiques, bougie, false)
                    .await
                    .is_none()
            {
                return;
            }
        }
        let mut verification_delai = tokio::time::interval(Duration::from_millis(100));
        loop {
            tokio::select! {
                reception = rx.recv() => {
                    let Some(bougie_sourcee) = reception else { return };
                    if let Some(bougie) = agregateur.recevoir(bougie_sourcee)
                        && self.traiter_bougie(historiques, bougie, false).await.is_none()
                    {
                        return;
                    }
                }
                _ = verification_delai.tick() => {
                    for bougie in agregateur.emettre_expirees() {
                        if self.traiter_bougie(historiques, bougie, false).await.is_none() {
                            return;
                        }
                    }
                }
            }
        }
    }

    /// Initialise les historiques fictifs et traite le flux simulé en continu.
    ///
    /// Sortie : `Ok(())` lorsque l'IHM ferme son canal ou que le flux s'arrête.
    async fn simulation(&self) -> Result<(), String> {
        let symboles = &self.config.paires.symboles;

        let mut historiques: Historiques = symboles
            .iter()
            .map(|s| {
                (
                    s.to_uppercase(),
                    generer_historique_fictif(
                        s,
                        &self.parametrages.resoudre(s).unite_temps,
                        BOUGIES_PRECHAUFFAGE,
                    ),
                )
            })
            .collect();

        self.ajouter_synthetiques(&mut historiques, None);
        self.amorcer(&historiques).await;
        if !self.publier_dernieres(&historiques).await {
            return Ok(());
        }
        self.statut("🟡 Simulation locale : prix fictifs");

        let (tx_bougies, rx_bougies) = mpsc::channel::<Bougie>(100);
        let mut flux = tokio::task::JoinSet::new();
        for (unite, groupe) in self.parametrages.par_unite(symboles) {
            let tx = tx_bougies.clone();
            flux.spawn(async move { simuler_flux_temps_reel(&groupe, &unite, tx).await });
        }
        drop(tx_bougies);
        tokio::select! {
            _ = flux.join_all() => {}
            _ = self.traiter_flux(&mut historiques, rx_bougies) => {}
        }
        Ok(())
    }

    /// Paires réelles nécessaires à une sélection : les paires réelles choisies et les
    /// composantes des paires calculées choisies.
    fn paires_reelles(&self, selection: &[String]) -> Vec<String> {
        let mut reelles: Vec<String> = Vec::new();
        let mut ajouter = |s: &str| {
            let s = s.to_uppercase();
            if !reelles.contains(&s) {
                reelles.push(s);
            }
        };
        for symbole in selection {
            match self.config.paires.synthetiques.get(&symbole.to_uppercase()) {
                Some(definition) => {
                    ajouter(&definition.numerateur);
                    ajouter(&definition.denominateur);
                }
                None => ajouter(symbole),
            }
        }
        reelles
    }

    /// Télécharge une paire sur Binance. Une paire en euros que Binance ne cote pas (ex.
    /// PAXGEUR) est reconstruite par produit : actif/BTC × BTC/EUR.
    ///
    /// Entrées : symbole, bornes en millisecondes.
    /// Sortie : `(préchauffage, plage, note)` ; la note décrit une reconstruction.
    async fn telecharger_binance(
        &self,
        symbole: &str,
        debut_ms: i64,
        fin_ms: i64,
    ) -> Result<(Vec<Bougie>, Vec<Bougie>, Option<String>), String> {
        let unite = &self.parametrages.resoudre(symbole).unite_temps;
        let direct =
            telecharger_periode_binance(symbole, unite, debut_ms, fin_ms, self.delai_reseau())
                .await;
        let erreur = match direct {
            Ok((prechauffage, plage)) if !plage.is_empty() => {
                return Ok((prechauffage, plage, None));
            }
            Ok(_) => format!("aucune donnée Binance pour {symbole}"),
            Err(erreur) => erreur,
        };
        let Some(base) = symbole
            .to_uppercase()
            .strip_suffix("EUR")
            .map(str::to_string)
        else {
            return Err(erreur);
        };
        if base == "BTC" || base.is_empty() {
            return Err(erreur);
        }
        let actif = format!("{base}BTC");
        info!("{symbole} absente de Binance : reconstruction par {actif} × BTCEUR");
        let (pre_a, plage_a) =
            telecharger_periode_binance(&actif, unite, debut_ms, fin_ms, self.delai_reseau())
                .await
                .map_err(|e| format!("{erreur} ; reconstruction impossible : {e}"))?;
        let (pre_p, plage_p) =
            telecharger_periode_binance("BTCEUR", unite, debut_ms, fin_ms, self.delai_reseau())
                .await
                .map_err(|e| format!("{erreur} ; reconstruction impossible : {e}"))?;
        let plage = reconstruire_par_produit(symbole, &plage_a, &plage_p);
        if plage.is_empty() {
            return Err(format!(
                "{erreur} ; reconstruction par {actif} × BTCEUR vide"
            ));
        }
        Ok((
            reconstruire_par_produit(symbole, &pre_a, &pre_p),
            plage,
            Some(format!(
                "{symbole} reconstruite par {actif} × BTCEUR (Binance)"
            )),
        ))
    }

    /// Télécharge sur Binance la plage `[debut, fin]` de chaque paire puis la rejoue bougie par bougie.
    ///
    /// Entrées : dates au format `AAAA-MM-JJ` et symboles à tester (réels ou calculés).
    /// Sortie : résultat du rejeu, ou erreur de date, de téléchargement, d'écriture ou de traitement.
    async fn test_periode(
        &self,
        debut: &str,
        fin: &str,
        symboles: &[String],
    ) -> Result<(), String> {
        let (debut_ms, fin_ms) = plage_en_millisecondes(debut, fin)?;
        if symboles.is_empty() {
            return Err("Sélectionnez au moins une paire à jouer.".into());
        }
        let reelles = self.paires_reelles(symboles);

        let mut historiques = Historiques::new();
        let mut rejeu = Vec::new();
        let mut sauvegarde: Vec<Bougie> = Vec::new();
        let mut notes = Vec::new();
        for (i, symbole) in reelles.iter().enumerate() {
            self.statut(format!(
                "Téléchargement de {symbole} ({}/{}) du {debut} au {fin}...",
                i + 1,
                reelles.len()
            ));
            let (prechauffage, plage, note) =
                self.telecharger_binance(symbole, debut_ms, fin_ms).await?;
            if plage.is_empty() {
                return Err(format!(
                    "Aucune donnée Binance pour {symbole} du {debut} au {fin}"
                ));
            }
            notes.extend(note);
            historiques.insert(symbole.to_uppercase(), prechauffage.clone());
            sauvegarde.extend(prechauffage);
            sauvegarde.extend(plage.iter().cloned());
            rejeu.extend(plage);
        }
        let selection: HashSet<String> = symboles.iter().map(|s| s.to_uppercase()).collect();
        self.ajouter_synthetiques(&mut historiques, Some(&selection));

        // Le jeu de données est conservé pour pouvoir le rejouer via le mode « Fichier Local ».
        let fichier = format!("historique_{}_{}.json", debut.trim(), fin.trim());
        let json = serde_json::to_string(&sauvegarde)
            .map_err(|e| format!("Sérialisation impossible : {e}"))?;
        tokio::fs::write(&fichier, json)
            .await
            .map_err(|e| format!("Écriture de '{fichier}' impossible : {e}"))?;
        info!("Jeu de données enregistré dans {fichier}");

        let mut description = format!("du {debut} au {fin} (données dans {fichier})");
        if !notes.is_empty() {
            description.push_str(&format!(" ; {}", notes.join(" ; ")));
        }
        self.rejouer(
            historiques,
            rejeu,
            &description,
            &format!("rapport_{}_{}.txt", debut.trim(), fin.trim()),
        )
        .await
    }

    /// Charge, filtre puis rejoue un fichier JSON contenant une liste de bougies.
    ///
    /// Entrées : chemin du fichier et symboles à tester (réels ou calculés).
    /// Sortie : résultat du rejeu, ou erreur si le fichier ou les symboles sont invalides.
    async fn test_fichier(&self, chemin: &str, symboles: &[String]) -> Result<(), String> {
        if !chemin.to_lowercase().ends_with(".json") {
            return Err("Seuls les fichiers JSON (liste de bougies) sont pris en charge".into());
        }
        if symboles.is_empty() {
            return Err("Sélectionnez au moins une paire à jouer.".into());
        }
        self.statut(format!("Lecture de {chemin}..."));

        let contenu = tokio::fs::read_to_string(chemin)
            .await
            .map_err(|e| format!("Lecture de '{chemin}' impossible : {e}"))?;
        let bougies: Vec<Bougie> = serde_json::from_str(&contenu)
            .map_err(|e| format!("Fichier '{chemin}' invalide : {e}"))?;
        let reelles = self.paires_reelles(symboles);
        let mut bougies = filtrer_bougies_par_symboles(bougies, &reelles, chemin)?;
        for bougie in &mut bougies {
            bougie.cloturee = true;
        }

        let mut historiques = Historiques::new();
        for bougie in &bougies {
            historiques
                .entry(bougie.symbole.to_uppercase())
                .or_default();
        }
        let selection: HashSet<String> = symboles.iter().map(|s| s.to_uppercase()).collect();
        self.ajouter_synthetiques(&mut historiques, Some(&selection));
        let nom = std::path::Path::new(chemin)
            .file_stem()
            .map_or("fichier".into(), |n| n.to_string_lossy().into_owned());
        self.rejouer(historiques, bougies, chemin, &format!("rapport_{nom}.txt"))
            .await
    }

    /// Analyse les bougies dans l'ordre chronologique, toutes paires confondues, puis écrit
    /// le rapport de mesure des alertes.
    ///
    /// Entrées : historiques de préchauffage, bougies à rejouer, description affichée du test et
    /// nom du fichier de rapport.
    /// Sortie : `Ok(())` à la fin ou à l'arrêt de l'IHM, sinon erreur de traitement.
    async fn rejouer(
        &self,
        mut historiques: Historiques,
        mut bougies: Vec<Bougie>,
        description: &str,
        fichier_rapport: &str,
    ) -> Result<(), String> {
        bougies.sort_by_key(|b| b.instant_ouverture);
        let total = bougies.len();
        self.statut(format!("Analyse de {total} bougies {description}..."));
        // Séries complètes (préchauffage + rejeu) pour la simulation en quantité de crypto.
        let series_simulation = self
            .rapport
            .is_some()
            .then(|| self.series_completes(&historiques, &bougies));
        self.amorcer(&historiques).await;

        let mut alertes = 0;
        for bougie in bougies {
            match self.traiter_bougie(&mut historiques, bougie, true).await {
                Some(true) => alertes += 1,
                Some(false) => {}
                None => return Ok(()),
            }
        }

        if let Some(collecte) = &self.rapport {
            let familles = self.familles_de(&historiques);
            let reglages = &self.config.backtest;
            let mut texte = rapport::rediger(
                &*collecte.lock().await,
                &familles,
                description,
                reglages.seuil_retournement,
                reglages.horizon,
            );
            if let Some((series, debut)) = series_simulation {
                self.statut("Simulation sortie/retour en quantité de crypto...".to_string());
                texte.push('\n');
                texte.push_str(&self.simulation_quantite(series, debut).await);
            }
            info!("\n{texte}");
            match tokio::fs::write(fichier_rapport, &texte).await {
                Ok(()) => {
                    let _ = self.tx_statut.send((
                        self.generation,
                        NotificationMoteur::Info(format!(
                            "📄 Rapport écrit dans {fichier_rapport}"
                        )),
                    ));
                }
                Err(e) => self.erreur(format!("Écriture de '{fichier_rapport}' impossible : {e}")),
            }
        }

        self.statut(format!(
            "✅ Test terminé {description} : {total} bougies analysées, {alertes} alertes (rapport : {fichier_rapport})"
        ));
        Ok(())
    }

    /// Séries complètes de chaque paire du rejeu : préchauffage puis bougies rejouées, les
    /// paires calculées étant reconstruites à partir de leurs composantes.
    ///
    /// Entrées : historiques de préchauffage (paires calculées comprises) et bougies rejouées
    /// (paires réelles).
    /// Sortie : séries par symbole et instant de la première bougie rejouée.
    fn series_completes(
        &self,
        historiques: &Historiques,
        bougies: &[Bougie],
    ) -> (
        BTreeMap<String, Vec<Bougie>>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) {
        let mut series: BTreeMap<String, Vec<Bougie>> = BTreeMap::new();
        for (symbole, historique) in historiques {
            if !self.config.paires.est_synthetique(symbole) {
                series.insert(symbole.clone(), historique.clone());
            }
        }
        for bougie in bougies {
            if let Some(serie) = series.get_mut(&bougie.symbole.to_uppercase()) {
                serie.push(bougie.clone());
            }
        }
        for serie in series.values_mut() {
            serie.sort_by_key(|b| b.instant_ouverture);
            serie.dedup_by_key(|b| b.instant_ouverture);
        }
        for (symbole, definition) in &self.config.paires.synthetiques {
            if !historiques.contains_key(symbole) {
                continue;
            }
            if let (Some(n), Some(d)) = (
                series.get(&definition.numerateur),
                series.get(&definition.denominateur),
            ) {
                let calculee = construire_historique(symbole, n, d);
                series.insert(symbole.clone(), calculee);
            }
        }
        (series, bougies.first().map(|b| b.instant_ouverture))
    }

    /// Jeux de réglages simulés : le réglage en cours puis ceux de `[backtest] comparer`.
    ///
    /// Sortie : `(nom, description, réglage de chaque paire)` ; un fichier illisible est
    /// signalé et ignoré.
    #[allow(clippy::type_complexity)]
    fn jeux_de_reglages(
        &self,
    ) -> Vec<(
        String,
        String,
        Box<dyn Fn(&str) -> ConfigurationStrategie + Send>,
    )> {
        let actuels = self.parametrages.clone();
        let mut jeux: Vec<(
            String,
            String,
            Box<dyn Fn(&str) -> ConfigurationStrategie + Send>,
        )> = vec![(
            "actuel".into(),
            format!(
                "réglages de la session (défaut : {})",
                actuels.generique.resume_confirmation(true)
            ),
            Box::new(move |s: &str| actuels.resoudre(s).clone()),
        )];
        for nom in &self.config.backtest.comparer {
            let actuels = self.parametrages.clone();
            if let Some(reglage) = ReglageConfirmation::depuis_nom(nom) {
                let description = reglage
                    .appliquer(actuels.generique.clone())
                    .resume_confirmation(true);
                jeux.push((
                    nom.trim().to_lowercase(),
                    description,
                    Box::new(move |s: &str| reglage.appliquer(actuels.resoudre(s).clone())),
                ));
                continue;
            }
            match Parametrages::charger(std::path::Path::new(nom.trim())) {
                Ok(p) => jeux.push((
                    nom.trim().to_string(),
                    format!(
                        "fichier {} (défaut : {})",
                        nom.trim(),
                        p.generique.resume_confirmation(true)
                    ),
                    Box::new(move |s: &str| p.resoudre(s).clone()),
                )),
                Err(e) => self.erreur(format!(
                    "Jeu de réglages « {nom} » ignoré dans la comparaison : {e}"
                )),
            }
        }
        jeux
    }

    /// Simule sorties et retours en quantité de crypto pour chaque jeu de réglages.
    ///
    /// Entrées : séries complètes par symbole et instant de la première bougie rejouée.
    /// Sortie : texte de la simulation et de la comparaison, à ajouter au rapport.
    async fn simulation_quantite(
        &self,
        series: BTreeMap<String, Vec<Bougie>>,
        debut: Option<chrono::DateTime<chrono::Utc>>,
    ) -> String {
        let Some(debut) = debut else {
            return String::new();
        };
        let jeux = self.jeux_de_reglages();
        let paires = self.config.paires.clone();
        let frais = self.config.backtest.frais_pourcent.clone();
        let coupure = NaiveDate::parse_from_str(
            self.config.backtest.debut_seconde_periode.trim(),
            "%Y-%m-%d",
        )
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| d.and_utc())
        .unwrap_or(debut);
        let calcul = tokio::task::spawn_blocking(move || {
            let simules: Vec<JeuSimule> = jeux
                .into_iter()
                .map(|(nom, description, reglage)| JeuSimule {
                    nom,
                    description,
                    series: series
                        .iter()
                        .map(|(symbole, bougies)| {
                            let strategie = reglage(symbole);
                            let volume = !paires.est_synthetique(symbole);
                            SerieSimulee {
                                symbole: symbole.clone(),
                                famille: paires.type_de(symbole),
                                instants: bougies.iter().map(|b| b.instant_ouverture).collect(),
                                clotures: bougies.iter().map(|b| b.cloture).collect(),
                                retournements: portefeuille::retournements_confirmes(
                                    bougies,
                                    &strategie,
                                    volume,
                                    HISTORIQUE_MAX,
                                ),
                                debut: bougies
                                    .iter()
                                    .take_while(|b| b.instant_ouverture < debut)
                                    .count(),
                            }
                        })
                        .collect(),
                })
                .collect();
            portefeuille::rediger(&simules, &frais, coupure)
        });
        calcul
            .await
            .unwrap_or_else(|e| format!("Simulation en quantité de crypto impossible : {e}\n"))
    }

    /// Reçoit les bougies d'un flux et les transmet une à une à l'analyse.
    ///
    /// Entrées : historiques à mettre à jour et canal de bougies.
    /// Sortie : se termine lorsque le canal est fermé ou que l'IHM ne reçoit plus les signaux.
    async fn traiter_flux(&self, historiques: &mut Historiques, mut rx: mpsc::Receiver<Bougie>) {
        while let Some(bougie) = rx.recv().await {
            if self
                .traiter_bougie(historiques, bougie, false)
                .await
                .is_none()
            {
                return;
            }
        }
    }

    /// Envoie à l'IHM le dernier état de chaque paire (dernière bougie clôturée).
    ///
    /// Entrée : historiques indexés par symbole.
    /// Sortie : `true` si tous les signaux ont été envoyés, `false` si l'IHM est fermée.
    async fn publier_dernieres(&self, historiques: &Historiques) -> bool {
        for (symbole, historique) in historiques {
            let Some(derniere) = historique.last() else {
                continue;
            };
            let synthetique = self.config.paires.est_synthetique(symbole);
            let Some(analyse) = analyser(
                historique,
                self.parametrages.resoudre(symbole),
                !synthetique,
            ) else {
                continue;
            };
            let infos = self.infos_signal(symbole, false).await;
            let signal = construire_signal(
                historique,
                derniere,
                &analyse,
                infos,
                self.generation,
                false,
            );
            if self.tx_ui.send(signal).await.is_err() {
                return false;
            }
        }
        true
    }

    /// Bougies récentes (évaluées sans notification) pour amorcer les niveaux d'alerte.
    const BOUGIES_AMORCAGE: usize = 100;

    /// Amorce les niveaux d'alerte sur la fin des historiques, sans rien notifier : un
    /// redémarrage ne renvoie pas d'alertes déjà connues.
    ///
    /// Entrée : historiques de préchauffage.
    async fn amorcer(&self, historiques: &Historiques) {
        let mut alertes = self.alertes.lock().await;
        *alertes = EtatAlertes::default();
        for (symbole, historique) in historiques {
            let strategie = self.parametrages.resoudre(symbole);
            let synthetique = self.config.paires.est_synthetique(symbole);
            let debut = historique
                .len()
                .saturating_sub(Self::BOUGIES_AMORCAGE)
                .max(1);
            for fin in debut..=historique.len() {
                if let Some(analyse) = analyser(&historique[..fin], strategie, !synthetique) {
                    alertes.paire(symbole).evaluer(
                        analyse.confirmation,
                        &analyse.signaux,
                        strategie.detection.min_signaux_precoces as usize,
                    );
                }
            }
        }
        let familles = self.familles_de(historiques);
        alertes.evaluer_generale(
            &familles,
            self.config.alertes.min_paires_diffusion,
            self.recence(),
        );
    }

    /// Famille de chaque paire de la session.
    fn familles_de(&self, historiques: &Historiques) -> BTreeMap<String, TypePaire> {
        historiques
            .keys()
            .map(|s| (s.clone(), self.config.paires.type_de(s)))
            .collect()
    }

    /// Ancienneté maximale (en bougies) d'un retournement confirmé compté dans la vigilance
    /// générale.
    fn recence(&self) -> u64 {
        u64::from(self.parametrages.generique.detection.validite)
    }

    /// Informations de niveau et de famille à joindre au signal d'une paire.
    async fn infos_signal(&self, symbole: &str, nouvelle_alerte: bool) -> InfosSignal {
        let alertes = self.alertes.lock().await;
        let niveau = alertes.niveau_affiche(symbole, self.recence());
        InfosSignal {
            niveau,
            tendance_confirmee: alertes
                .paires
                .get(symbole)
                .and_then(|p| p.tendance_confirmee),
            generale: alertes.generale,
            famille: self.config.paires.type_de(symbole),
            synthetique: self.config.paires.est_synthetique(symbole),
            sources: self
                .sources_paires
                .lock()
                .map(|s| s.get(symbole).cloned().unwrap_or_default())
                .unwrap_or_default(),
            nouvelle_alerte,
        }
    }

    /// Ajoute aux historiques les paires calculées dont les deux composantes sont présentes.
    ///
    /// Entrées : historiques des paires réelles, et sélection éventuelle (backtest) : une paire
    /// calculée absente de la sélection est ignorée.
    fn ajouter_synthetiques(
        &self,
        historiques: &mut Historiques,
        selection: Option<&HashSet<String>>,
    ) {
        for (symbole, definition) in &self.config.paires.synthetiques {
            if selection.is_some_and(|s| !s.contains(symbole)) {
                continue;
            }
            let (Some(numerateur), Some(denominateur)) = (
                historiques.get(&definition.numerateur),
                historiques.get(&definition.denominateur),
            ) else {
                continue;
            };
            let unite_n = &self
                .parametrages
                .resoudre(&definition.numerateur)
                .unite_temps;
            let unite_d = &self
                .parametrages
                .resoudre(&definition.denominateur)
                .unite_temps;
            if unite_n != unite_d {
                let message = format!(
                    "{symbole} ignorée : {} ({unite_n}) et {} ({unite_d}) n'ont pas la même période",
                    definition.numerateur, definition.denominateur
                );
                warn!("{message}");
                self.erreur(message);
                continue;
            }
            let mut historique = construire_historique(symbole, numerateur, denominateur);
            if historique.len() > HISTORIQUE_MAX {
                historique.drain(..historique.len() - HISTORIQUE_MAX);
            }
            historiques.insert(symbole.clone(), historique);
        }
    }

    /// Bougies des paires calculées qu'une bougie réelle permet de produire.
    ///
    /// Entrées : historiques et bougie réelle reçue (ouverte ou clôturée).
    /// Sortie : bougies calculées à analyser ensuite (clôturées une seule fois).
    async fn bougies_synthetiques(
        &self,
        historiques: &Historiques,
        bougie: &Bougie,
    ) -> Vec<Bougie> {
        let symbole = bougie.symbole.to_uppercase();
        if self.config.paires.synthetiques.is_empty()
            || self.config.paires.est_synthetique(&symbole)
        {
            return Vec::new();
        }
        let mut courantes = self.courantes.lock().await;
        courantes.insert(symbole.clone(), bougie.clone());
        let mut produites = Vec::new();
        for (synthetique, definition) in &self.config.paires.synthetiques {
            let numerateur = definition.numerateur == symbole;
            if !numerateur && definition.denominateur != symbole {
                continue;
            }
            let Some(historique) = historiques.get(synthetique) else {
                continue;
            };
            let autre = if numerateur {
                &definition.denominateur
            } else {
                &definition.numerateur
            };
            let meme_heure = |b: &&Bougie| b.instant_ouverture == bougie.instant_ouverture;
            let Some(autre_bougie) = courantes.get(autre).filter(meme_heure).or_else(|| {
                historiques
                    .get(autre)
                    .and_then(|h| h.last())
                    .filter(meme_heure)
            }) else {
                continue;
            };
            let (n, d) = if numerateur {
                (bougie, autre_bougie)
            } else {
                (autre_bougie, bougie)
            };
            let Some(combinee) = combiner(synthetique, n, d) else {
                continue;
            };
            // Une heure déjà clôturée pour la paire calculée n'est plus traitée.
            if historique
                .last()
                .is_some_and(|l| l.instant_ouverture >= combinee.instant_ouverture)
            {
                continue;
            }
            produites.push(combinee);
        }
        produites
    }

    /// Traite une bougie réelle, puis les bougies des paires calculées qu'elle produit.
    ///
    /// Entrées : historiques à modifier, bougie à analyser et indicateur de rejeu.
    /// Sortie : `Some(nouvelle_alerte)` si l'envoi réussit et si le symbole est connu, sinon `None`.
    async fn traiter_bougie(
        &self,
        historiques: &mut Historiques,
        bougie: Bougie,
        rejeu: bool,
    ) -> Option<bool> {
        let synthetiques = self.bougies_synthetiques(historiques, &bougie).await;
        let resultat = self.analyser_et_publier(historiques, bougie, rejeu).await?;
        for synthetique in synthetiques {
            self.analyser_et_publier(historiques, synthetique, rejeu)
                .await?;
        }
        Some(resultat)
    }

    /// Met à jour l'historique, analyse une bougie, évalue les niveaux d'alerte sur une bougie
    /// clôturée (avec les notifications Telegram en temps réel) et envoie le signal à l'IHM.
    ///
    /// Entrées : historiques à modifier, bougie à analyser et indicateur de rejeu.
    /// Sortie : `Some(nouvelle_alerte)` si l'envoi réussit et si le symbole est connu, sinon `None`.
    async fn analyser_et_publier(
        &self,
        historiques: &mut Historiques,
        bougie: Bougie,
        rejeu: bool,
    ) -> Option<bool> {
        let symbole = bougie.symbole.to_uppercase();
        let familles = self.familles_de(historiques);
        let historique = historiques.get_mut(&symbole)?;

        // Une bougie en cours (mise à jour ~toutes les 2 s) n'est analysée qu'à titre provisoire.
        let provisoire;
        let serie: &[Bougie] = if bougie.cloturee {
            historique.push(bougie.clone());
            if historique.len() > HISTORIQUE_MAX {
                historique.remove(0);
            }
            historique.as_slice()
        } else {
            provisoire = [historique.as_slice(), std::slice::from_ref(&bougie)].concat();
            &provisoire
        };

        let strategie = self.parametrages.resoudre(&symbole);
        let synthetique = self.config.paires.est_synthetique(&symbole);
        let analyse = analyser(serie, strategie, !synthetique)?;

        let mut nouvelle_alerte = false;
        let mut messages: Vec<(TypeNotification, String)> = Vec::new();
        if bougie.cloturee {
            let recence = self.recence();
            let mut alertes = self.alertes.lock().await;
            let (niveau, a_notifier) = alertes.paire(&symbole).evaluer(
                analyse.confirmation,
                &analyse.signaux,
                strategie.detection.min_signaux_precoces as usize,
            );
            let (generale, generale_a_notifier) = alertes.evaluer_generale(
                &familles,
                self.config.alertes.min_paires_diffusion,
                recence,
            );
            nouvelle_alerte = a_notifier;
            let emission = horodatage_emission(&bougie, rejeu);

            if let (true, Some(sens)) = (a_notifier, niveau.direction) {
                // Seules les confirmations sont des signaux d'action ; la vigilance (⚠️ ou 🔵
                // reprise possible) est une information, envoyée seulement si elle est cochée.
                let type_notification = match (niveau.niveau, sens) {
                    (NiveauAlerte::Confirme, DirectionAlerte::Hausse) => TypeNotification::Reprise,
                    (NiveauAlerte::Confirme, _) => TypeNotification::Retournement,
                    _ => TypeNotification::Vigilance,
                };
                let criteres = strategie.resume_confirmation(!synthetique);
                let ouverture = bougie
                    .instant_ouverture
                    .with_timezone(&Local)
                    .format("%d/%m/%Y %H:%M")
                    .to_string();
                let message = message_paire(&AlertePaire {
                    symbole: &symbole,
                    famille: self.config.paires.type_de(&symbole),
                    niveau: niveau.niveau,
                    sens,
                    unite: &bougie.unite_temps,
                    prix: bougie.cloture,
                    signaux: &analyse.signaux,
                    rsi: analyse.rsi,
                    criteres: &criteres,
                    ouverture: &ouverture,
                    horodatage: &emission,
                });
                if !rejeu {
                    info!("{}", message.replace('\n', " | "));
                }
                messages.push((type_notification, message));
            }
            if let (true, Some(sens)) = (generale_a_notifier, generale) {
                let paires: Vec<String> = alertes
                    .paires
                    .iter()
                    .filter(|(_, p)| p.en_alerte(sens, recence))
                    .map(|(s, _)| s.clone())
                    .collect();
                let message = message_generale(sens, &paires, &emission);
                if !rejeu {
                    info!("{}", message.replace('\n', " | "));
                }
                messages.push((TypeNotification::VigilanceGenerale, message));
            }

            if let Some(rapport) = &self.rapport {
                rapport
                    .lock()
                    .await
                    .paires
                    .entry(symbole.clone())
                    .or_default()
                    .push(PointRapport {
                        instant: bougie.instant_ouverture,
                        cloture: bougie.cloture,
                        niveau: niveau.niveau,
                        direction: niveau.direction,
                        generale,
                        nouveau: a_notifier,
                    });
            }
        }

        // Notifications : temps réel uniquement (le notificateur est absent sinon).
        if !rejeu && let Some(notificateur) = &self.notificateur {
            for (type_notification, message) in messages {
                if let Err(erreur) = notificateur.notifier(type_notification, message).await {
                    error!("Impossible d'envoyer l'alerte Telegram : {erreur}");
                }
            }
        }

        let infos = self.infos_signal(&symbole, nouvelle_alerte).await;
        let signal = construire_signal(serie, &bougie, &analyse, infos, self.generation, rejeu);
        self.tx_ui.send(signal).await.ok()?;
        Some(nouvelle_alerte)
    }
}

/// Niveau, famille et sources d'une paire, joints à son signal.
struct InfosSignal {
    niveau: NiveauPaire,
    tendance_confirmee: Option<DirectionAlerte>,
    generale: Option<DirectionAlerte>,
    famille: TypePaire,
    synthetique: bool,
    sources: Vec<String>,
    nouvelle_alerte: bool,
}

/// Heure d'émission d'une alerte : heure courante en direct ; en rejeu, clôture de la bougie
/// (ouverture + durée de la période), moment où l'alerte serait partie.
///
/// Entrées : bougie clôturée et indicateur de rejeu.
/// Sortie : date et heure locales.
fn horodatage_emission(bougie: &Bougie, rejeu: bool) -> String {
    if rejeu {
        let cloture = bougie.instant_ouverture
            + duree_unite(&bougie.unite_temps).unwrap_or_else(chrono::Duration::zero);
        cloture
            .with_timezone(&Local)
            .format("%d/%m/%Y %H:%M:%S")
            .to_string()
    } else {
        horodatage(bougie, false)
    }
}

/// Horodatage affiché d'une bougie : heure d'ouverture en rejeu, heure courante en direct.
fn horodatage(bougie: &Bougie, rejeu: bool) -> String {
    if rejeu {
        bougie
            .instant_ouverture
            .with_timezone(&Local)
            .format("%d/%m/%Y %H:%M:%S")
    } else {
        Local::now().format("%d/%m/%Y %H:%M:%S")
    }
    .to_string()
}

/// Construit le signal visuel d'une bougie analysée.
///
/// Entrées : série analysée, bougie, analyse, niveau et informations de la paire, génération
/// de session et mode rejeu.
/// Sortie : signal prêt à être envoyé à l'IHM.
fn construire_signal(
    serie: &[Bougie],
    bougie: &Bougie,
    analyse: &AnalyseBougie,
    infos: InfosSignal,
    generation: u64,
    rejeu: bool,
) -> SignalVisuel {
    // 🟢 Calme : rien à signaler, journalisé seulement en mode débogage (bruit sinon).
    if !rejeu && bougie.cloturee && infos.niveau.niveau == NiveauAlerte::Calme {
        tracing::debug!(
            "📊 ANALYSE | {} | Calme | Score: {}/100 | Prix: {:.8}",
            bougie.symbole,
            analyse.score,
            bougie.cloture
        );
    } else if !rejeu && bougie.cloturee {
        info!(
            "📊 ANALYSE | {} | {} | Score: {}/100 | Prix: {:.8} | ADX: {:.1} | RSI: {}",
            bougie.symbole,
            infos.niveau.niveau.libelle(infos.niveau.direction),
            analyse.score,
            bougie.cloture,
            analyse.adx.map_or(0.0, |m| m.adx),
            analyse.rsi.map_or("–".to_string(), |r| format!("{r:.1}"))
        );
    }
    SignalVisuel {
        generation,
        symbole: bougie.symbole.to_uppercase(),
        prix: bougie.cloture,
        prix_precedent: serie
            .len()
            .checked_sub(2)
            .map_or(bougie.cloture, |i| serie[i].cloture),
        score: analyse.score,
        adx: analyse.adx.map_or(0.0, |m| m.adx),
        adx_valide: analyse.adx_valide,
        ratio_volume: analyse.ratio_volume,
        volume_valide: analyse.volume_valide,
        tendance: analyse.tendance,
        est_alerte: analyse.est_alerte,
        unite: bougie.unite_temps.clone(),
        horodatage: horodatage(bougie, rejeu),
        niveau: infos.niveau.niveau,
        direction_alerte: infos.niveau.direction,
        tendance_confirmee: infos.tendance_confirmee,
        vigilance_generale: infos.generale,
        rsi: analyse.rsi,
        di_plus: analyse.adx.map(|m| m.di_plus),
        di_moins: analyse.adx.map(|m| m.di_moins),
        adx_en_hausse: analyse.adx.is_some_and(|m| m.adx_en_hausse),
        type_paire: infos.famille,
        synthetique: infos.synthetique,
        sources: infos.sources,
        signaux_detection: analyse.signaux.clone(),
        nouvelle_alerte: infos.nouvelle_alerte,
    }
}

/// Télécharge sur Binance le préchauffage et la plage d'une paire (bougies clôturées).
///
/// Entrées : symbole, période, bornes en millisecondes et délai entre requêtes.
/// Sortie : `(préchauffage, plage)`, ou erreur de téléchargement.
async fn telecharger_periode_binance(
    symbole: &str,
    unite: &str,
    debut_ms: i64,
    fin_ms: i64,
    delai: Option<Duration>,
) -> Result<(Vec<Bougie>, Vec<Bougie>), String> {
    let mut prechauffage = telecharger_bougies_periode(
        symbole,
        unite,
        None,
        Some(debut_ms - 1),
        BOUGIES_PRECHAUFFAGE,
        delai,
    )
    .await
    .map_err(|e| format!("Préchauffage impossible pour {symbole} : {e}"))?;
    prechauffage.retain(|b| b.cloturee);
    let mut plage = telecharger_plage_bougies(symbole, unite, debut_ms, fin_ms, delai)
        .await
        .map_err(|e| format!("Téléchargement impossible pour {symbole} : {e}"))?;
    plage.retain(|b| b.cloturee);
    Ok((prechauffage, plage))
}

/// Vérifie les symboles demandés et retire les autres bougies du fichier chargé.
///
/// Entrées : bougies lues, symboles à conserver et chemin utilisé dans les messages d'erreur.
/// Sortie : bougies filtrées ou erreur si le fichier est vide ou ne contient pas une paire demandée.
fn filtrer_bougies_par_symboles(
    mut bougies: Vec<Bougie>,
    symboles: &[String],
    chemin: &str,
) -> Result<Vec<Bougie>, String> {
    if bougies.is_empty() {
        return Err(format!("Le fichier '{chemin}' ne contient aucune bougie"));
    }
    if symboles.is_empty() {
        return Err("Sélectionnez au moins une paire à jouer.".into());
    }

    let symboles_demandes: HashSet<String> = symboles.iter().map(|s| s.to_uppercase()).collect();
    let symboles_fichier: HashSet<String> =
        bougies.iter().map(|b| b.symbole.to_uppercase()).collect();
    let absents: Vec<String> = symboles_demandes
        .difference(&symboles_fichier)
        .cloned()
        .collect();
    if !absents.is_empty() {
        return Err(format!(
            "Paire(s) absente(s) du fichier '{chemin}' : {}",
            absents.join(", ")
        ));
    }

    bougies.retain(|b| symboles_demandes.contains(&b.symbole.to_uppercase()));
    Ok(bougies)
}

/// Convertit deux dates `AAAA-MM-JJ` en bornes UTC en millisecondes, fin de journée incluse.
///
/// Entrées : date de début et date de fin.
/// Sortie : intervalle Unix en millisecondes inclusif, ou erreur si les dates sont invalides.
fn plage_en_millisecondes(debut: &str, fin: &str) -> Result<(i64, i64), String> {
    let lire = |texte: &str, nom: &str| {
        NaiveDate::parse_from_str(texte.trim(), "%Y-%m-%d")
            .map_err(|_| format!("Date de {nom} invalide : « {texte} » (format AAAA-MM-JJ)"))
    };
    let debut = lire(debut, "début")?;
    let fin = lire(fin, "fin")?;
    if fin < debut {
        return Err("La date de fin précède la date de début".into());
    }

    let minuit = |date: NaiveDate| {
        date.and_hms_opt(0, 0, 0)
            .map(|dt| dt.and_utc().timestamp_millis())
            .ok_or_else(|| "Date hors limites".to_string())
    };
    let lendemain = fin.succ_opt().ok_or("Date hors limites")?;
    Ok((minuit(debut)?, minuit(lendemain)? - 1))
}

fn libelle_mode(mode: ModeExecution) -> &'static str {
    match mode {
        ModeExecution::TempsReel => "temps réel",
        ModeExecution::Simulation => "simulation",
        ModeExecution::BacktestPeriode => "rejeu par période",
        ModeExecution::BacktestFichier => "rejeu de fichier",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn bougie_test(symbole: &str) -> Bougie {
        Bougie {
            symbole: symbole.to_string(),
            unite_temps: "1d".to_string(),
            instant_ouverture: Utc.timestamp_opt(1_700_000_000, 0).unwrap(),
            ouverture: 1.0,
            haut: 1.0,
            bas: 1.0,
            cloture: 1.0,
            volume: 1.0,
            cloturee: true,
        }
    }

    #[test]
    fn convertit_la_plage_de_dates_en_millisecondes_utc() {
        let (debut, fin) = plage_en_millisecondes("2026-01-01", "2026-01-01").unwrap();
        assert_eq!(debut, 1_767_225_600_000);
        assert_eq!(fin - debut, 86_400_000 - 1);
    }

    #[test]
    fn rejette_les_plages_invalides() {
        assert!(plage_en_millisecondes("2026-02-01", "2026-01-01").is_err());
        assert!(plage_en_millisecondes("01/01/2026", "2026-01-02").is_err());
        assert!(plage_en_millisecondes("2026-01-01", "").is_err());
    }

    #[test]
    fn filtre_le_fichier_local_selon_les_paires_selectionnees() {
        let bougies = vec![
            bougie_test("BTCEUR"),
            bougie_test("ETHEUR"),
            bougie_test("SOLEUR"),
        ];
        let selection = vec!["btceur".to_string(), "SOLEUR".to_string()];

        let filtrees =
            filtrer_bougies_par_symboles(bougies, &selection, "historique.json").unwrap();

        assert_eq!(
            filtrees
                .iter()
                .map(|b| b.symbole.as_str())
                .collect::<Vec<_>>(),
            vec!["BTCEUR", "SOLEUR"]
        );
    }

    #[test]
    fn signale_les_paires_selectionnees_absentes_du_fichier() {
        let erreur = filtrer_bougies_par_symboles(
            vec![bougie_test("BTCEUR")],
            &["SOLEUR".to_string()],
            "historique.json",
        )
        .unwrap_err();

        assert!(erreur.contains("SOLEUR"));
    }
}
