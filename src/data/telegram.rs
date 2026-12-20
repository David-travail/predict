use crate::config::ChoixNotifications;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};
use tokio::sync::{mpsc, oneshot};
use tracing::{error, info};

const CAPACITE_FILE: usize = 32;
const LONGUEUR_MAX_EXTRAIT: usize = 500;

enum CommandeTelegram {
    Message(String),
    /// Message envoyé quel que soit le choix ; le résultat de l'envoi est renvoyé.
    Test(String, oneshot::Sender<Result<(), String>>),
    Attendre(oneshot::Sender<()>),
}

/// Type d'une notification, filtré par `ChoixNotifications`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeNotification {
    Demarrage,
    Arret,
    PresenceIhm,
    /// 🔴 Retournement à la baisse confirmé.
    Retournement,
    /// ⚠️ Vigilance sur une paire (ou 🔵 reprise possible) : information, désactivée par défaut.
    Vigilance,
    /// 🟠 Vigilance générale (marché entier) : information, désactivée par défaut.
    VigilanceGenerale,
    /// 🔵 Reprise confirmée (retournement à la hausse).
    Reprise,
}

impl ChoixNotifications {
    /// Indique si un type de notification est à envoyer.
    pub fn autorise(&self, type_notification: TypeNotification) -> bool {
        match type_notification {
            TypeNotification::Demarrage => self.demarrage,
            TypeNotification::Arret => self.arret,
            TypeNotification::PresenceIhm => self.presence_ihm,
            TypeNotification::Retournement => self.retournements,
            TypeNotification::Vigilance => self.vigilance,
            TypeNotification::VigilanceGenerale => self.vigilance_generale,
            TypeNotification::Reprise => self.reprise,
        }
    }
}

#[derive(Clone)]
pub struct ConfigurationTelegram {
    jeton_bot: String,
    identifiant_chat: String,
}

impl ConfigurationTelegram {
    pub fn depuis_identifiants(jeton_bot: String, identifiant_chat: String) -> Self {
        Self {
            jeton_bot,
            identifiant_chat,
        }
    }

    /// Démarre la file d'envoi Telegram, traitée indépendamment du moteur.
    ///
    /// Entrée : notifications à envoyer au départ (modifiables ensuite par `definir_choix`).
    /// Sortie : expéditeur borné des notifications du moteur.
    pub fn demarrer(self, choix: ChoixNotifications) -> NotificateurTelegram {
        let (tx, mut rx) = mpsc::channel::<CommandeTelegram>(CAPACITE_FILE);
        tokio::spawn(async move {
            let client = match crate::data::reseau::client_http() {
                Ok(client) => client,
                Err(_) => {
                    error!("Impossible de créer le client HTTP pour Telegram.");
                    return;
                }
            };

            while let Some(commande) = rx.recv().await {
                match commande {
                    CommandeTelegram::Message(message) => {
                        if let Err(erreur) = envoyer_message(&client, &self, &message).await {
                            error!("Échec d'envoi de notification Telegram : {erreur}");
                        }
                    }
                    CommandeTelegram::Test(message, reponse) => {
                        let resultat = envoyer_message(&client, &self, &message).await;
                        if let Err(erreur) = &resultat {
                            error!("Échec d'envoi du message Telegram de test : {erreur}");
                        }
                        let _ = reponse.send(resultat);
                    }
                    CommandeTelegram::Attendre(reponse) => {
                        let _ = reponse.send(());
                    }
                }
            }
        });
        NotificateurTelegram {
            tx,
            choix: Arc::new(RwLock::new(choix)),
        }
    }
}

/// Expéditeur des notifications ; ses clones partagent la file et le choix des notifications.
#[derive(Clone)]
pub struct NotificateurTelegram {
    tx: mpsc::Sender<CommandeTelegram>,
    choix: Arc<RwLock<ChoixNotifications>>,
}

impl NotificateurTelegram {
    /// Remplace, pour tous les clones, les notifications à envoyer.
    pub fn definir_choix(&self, choix: ChoixNotifications) {
        *self.choix.write().unwrap_or_else(|e| e.into_inner()) = choix;
    }

    /// Indique si un type de notification est actuellement à envoyer.
    pub fn autorise(&self, type_notification: TypeNotification) -> bool {
        self.choix
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .autorise(type_notification)
    }

    /// Ajoute un message à la file sans attendre la réponse du service Telegram ; ne fait rien
    /// si ce type de notification est désactivé.
    ///
    /// Entrées : type de la notification et texte à transmettre.
    /// Sortie : erreur si le service d'envoi est arrêté.
    pub async fn notifier(
        &self,
        type_notification: TypeNotification,
        message: String,
    ) -> Result<(), String> {
        if !self.autorise(type_notification) {
            return Ok(());
        }
        self.tx
            .send(CommandeTelegram::Message(message))
            .await
            .map_err(|_| "Le service d'envoi Telegram est arrêté.".into())
    }

    /// Envoie un message de test, même si toutes les notifications sont désactivées, et attend
    /// la réponse de l'API Telegram (après les messages déjà en file).
    ///
    /// Entrée : texte à transmettre.
    /// Sortie : erreur d'envoi rapportée par Telegram, ou service d'envoi arrêté.
    pub async fn tester(&self, message: String) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(CommandeTelegram::Test(message, tx))
            .await
            .map_err(|_| "Le service d'envoi Telegram est arrêté.".to_string())?;
        rx.await
            .map_err(|_| "Le service d'envoi Telegram s'est arrêté.".to_string())?
    }

    /// Attend le traitement des notifications déjà ajoutées à la file.
    ///
    /// Sortie : erreur si le service d'envoi s'arrête avant d'avoir vidé la file.
    pub async fn attendre_envoi(&self) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(CommandeTelegram::Attendre(tx))
            .await
            .map_err(|_| "Le service d'envoi Telegram est arrêté.".to_string())?;
        rx.await
            .map_err(|_| "Le service d'envoi Telegram s'est arrêté.".to_string())
    }
}

#[derive(Serialize)]
struct RequeteMessage<'a> {
    chat_id: &'a str,
    text: &'a str,
}

#[derive(Deserialize)]
struct ReponseTelegram {
    ok: bool,
    description: Option<String>,
}

async fn envoyer_message(
    client: &Client,
    configuration: &ConfigurationTelegram,
    message: &str,
) -> Result<(), String> {
    info!(
        "Envoi Telegram vers chat {} : {}",
        configuration.identifiant_chat, message
    );
    let url = format!(
        "https://api.telegram.org/bot{}/sendMessage",
        configuration.jeton_bot
    );
    let reponse = client
        .post(url)
        .json(&RequeteMessage {
            chat_id: &configuration.identifiant_chat,
            text: message,
        })
        .send()
        .await
        .map_err(|_| "Impossible de joindre l'API Telegram.".to_string())?;
    let statut = reponse.status();
    let corps = reponse
        .text()
        .await
        .map_err(|_| "Impossible de lire la réponse de l'API Telegram.".to_string())?;
    let resultat: ReponseTelegram = serde_json::from_str(&corps).map_err(|_| {
        let extrait = extrait_reponse(&corps, &configuration.jeton_bot);
        format!("Réponse HTTP {statut} non conforme à l'API Telegram; contenu reçu : {extrait}")
    })?;

    if !statut.is_success() || !resultat.ok {
        let description = resultat
            .description
            .unwrap_or_else(|| "réponse Telegram avec ok=false".to_string());
        let description = extrait_reponse(&description, &configuration.jeton_bot);
        return Err(format!("Réponse Telegram HTTP {statut} : {description}"));
    }
    Ok(())
}

fn extrait_reponse(corps: &str, jeton_bot: &str) -> String {
    let corps = if jeton_bot.is_empty() {
        corps.to_owned()
    } else {
        corps.replace(jeton_bot, "[jeton masqué]")
    };
    let mut nettoye = String::new();
    let mut caracteres = corps.chars().peekable();
    while let Some(caractere) = caracteres.next() {
        if caractere == '\u{1b}' {
            if caracteres.peek() == Some(&'[') {
                caracteres.next();
                for caractere in caracteres.by_ref() {
                    if ('@'..='~').contains(&caractere) {
                        break;
                    }
                }
            } else {
                caracteres.next();
            }
        } else if caractere.is_control() {
            nettoye.push(' ');
        } else {
            nettoye.push(caractere);
        }
    }

    let compact = nettoye.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut extrait: String = compact.chars().take(LONGUEUR_MAX_EXTRAIT).collect();
    if compact.chars().count() > LONGUEUR_MAX_EXTRAIT {
        extrait.push_str("...");
    }
    if extrait.is_empty() {
        "[réponse vide]".into()
    } else {
        extrait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nettoie_et_masque_le_corps_de_reponse() {
        let corps = "\u{1b}[31mproxy refuse le jeton-secret\u{1b}[0m\nHTML";
        assert_eq!(
            extrait_reponse(corps, "jeton-secret"),
            "proxy refuse le [jeton masqué] HTML"
        );
    }

    #[test]
    fn limite_la_taille_de_l_extrait() {
        let extrait = extrait_reponse(&"x".repeat(LONGUEUR_MAX_EXTRAIT + 10), "token");
        assert_eq!(extrait.chars().count(), LONGUEUR_MAX_EXTRAIT + 3);
        assert!(extrait.ends_with("..."));
    }
}
