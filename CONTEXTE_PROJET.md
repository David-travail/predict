# Predict – Détecteur de tendances crypto H24 : contexte du projet

Document de contexte destiné à un assistant (Claude) qui aide sur ce projet. Il décrit
le but, l'architecture, le code, le déploiement et les conventions. Le code source fait
foi en cas de divergence. État au 30 novembre 2026 (branche `communication-par-interrogation`).

---

## 1. En bref

- **But** : surveiller en continu (24 h/24) des paires crypto en euros (`BTCEUR`, `ETHEUR`,
  `XRPEUR`, `SOLEUR`), calculer un score de tendance à partir d'indicateurs techniques
  (EMA, Supertrend, ADX, volume), afficher les signaux dans une interface graphique et
  envoyer des notifications Telegram (retournements de tendance, démarrage/arrêt, connexions).
- **Ce n'est pas un robot de trading** : aucun ordre n'est passé, l'outil ne fait que
  détecter et alerter.
- **Langage** : Rust (édition 2024), un seul binaire `predict` qui joue plusieurs rôles
  selon les options : moteur serveur, IHM, les deux ensemble, ou console.
- **Utilisateur** : un développeur unique, francophone. Tout est en français : code
  (identifiants, commentaires), interface, journaux, documentation, messages de commit.
- **Dépôt** : `github.com/David-travail/predict` (branche principale `master`). Sur le Mac,
  le dossier de travail est `/Volumes/DDT1/DEV/predict`.

## 2. Déploiement réel

```
┌──────────── Raspberry Pi 5 (Linux aarch64) ────────────┐        ┌──────── Mac (macOS) ────────┐
│ /srv/predict/predict --serve   (écoute 0.0.0.0:8765)   │◄─TCP──►│ Predict.app (IHM)           │
│  • analyse en continu, flux Binance/Kraken/Coinbase    │  JSON  │  --connect 192.168.1.128:8765│
│  • envoie les notifications Telegram                   │        │  interroge toutes les 1 s    │
│  • config.toml, parametres.toml, .telegram.toml        │        └──────────────────────────────┘
│  • lancé/arrêté par serveur.sh                         │
└────────────────────────────────────────────────────────┘
```

- Le **moteur** tourne en permanence sur le Pi, lancé par `serveur.sh` (détaché du terminal).
- L'**IHM** tourne sur le Mac ; elle ne fait qu'interroger le moteur. **C'est le moteur, pas
  l'IHM, qui envoie les messages Telegram.**
- Réseau local de confiance uniquement : pas d'authentification ni de chiffrement.

## 3. Modes de lancement (`src/main.rs`, struct `Arguments`, clap)

| Commande | Rôle |
|---|---|
| `predict --serve [--listen IP:PORT]` | Moteur + serveur de contrôle (défaut `0.0.0.0:8765`). Arrêt : Ctrl+C / SIGINT. Fermer l'IHM ne l'arrête pas. |
| `predict [--connect IP:PORT]` | IHM seule, connectée à un moteur (défaut `127.0.0.1:8765`). |
| `predict --local` | Moteur et IHM dans le même processus (serveur interne sur `127.0.0.1`, port libre, même protocole). Fermer la fenêtre arrête tout. |
| `predict --console [--mode M]` | Analyse console sans IHM. `M` = `temps-reel` (défaut), `simulation`, `periode` (`--debut`/`--fin AAAA-MM-JJ`), `fichier` (`--fichier x.json`). |
| `--config <chemin>` | Fichier de configuration explicite. |

Modes d'exécution du moteur (`ModeExecution`) : `TempsReel`, `Simulation` (prix fictifs),
`BacktestPeriode` (télécharge Binance, enregistre `historique_<début>_<fin>.json`),
`BacktestFichier` (rejoue un JSON de bougies). L'IHM peut changer de mode à chaud.

## 4. Organisation du code (~8 700 lignes)

```
src/
├── main.rs        Point d'entrée : options, configuration, journaux, boucle `moteur`,
│                  traitement des bougies (`traiter_bougie`), `construire_signal`,
│                  `calculer_tendance`, `detecter_retournement`, modes console/backtest.
├── config.rs      `ConfigurationApplication` (config.toml), `Parametrages` (parametres.toml,
│                  réglage Défaut + réglages propres par paire), secrets Telegram,
│                  `ChoixNotifications` (réécrit avec toml_edit), validation, migration.
├── protocole.rs   Contrat IHM ↔ moteur : `RequeteIhm`, `ReponseMoteur`, `EtatMoteur`,
│                  `Evenement`, lecture/écriture de lignes JSON limitées à 1 Mio.
├── ipc.rs         Serveur du moteur : instantané, journal d'événements, générations,
│                  présence des IHM, traitement des requêtes, mesure CPU/mémoire (sysinfo).
├── client.rs      Côté IHM : thread réseau tokio, interrogation périodique, curseur,
│                  détection de redémarrage du moteur, `echanger()` (1 connexion/requête).
├── serveurs.rs   Adresses des moteurs : validation de la saisie, serveurs récents (.predict_connect).
├── ui.rs          IHM eframe/egui 0.36 (`ApplicationCryptobot`) ; aussi les types partagés
│                  `ModeExecution`, `CommandeMoteur`, `NotificationMoteur`, `SignalVisuel`.
├── ui/vues.rs     Les quatre vues de l'IHM et leurs palettes (`Vue`, `Palette`).
├── ui/filtre.rs   Filtre du journal par type d'alerte et texte copié du journal.
├── core/
│   ├── models.rs      (module `modeles`) `Bougie`, `Tendance`, `DirectionAlerte`, `TypePaire`.
│   ├── scoring.rs     `calculer_score` (0/40/70/100).
│   ├── detection.rs   `analyser` : confirmation, score, RSI et signaux précoces d'une bougie.
│   ├── niveaux.rs     Niveaux d'alerte, vigilance générale, anti-répétition.
│   ├── messages.rs    Textes Telegram par famille de paire.
│   ├── synthetiques.rs Paires calculées (A ÷ B) et reconstruction par produit.
│   ├── rapport.rs     Rapport de backtest (retournements majeurs, délais, fausses alertes).
│   └── portefeuille.rs Simulation sortie/retour en quantité de crypto, comparaison de jeux.
├── indicators/    ema, supertrend, adx (+ DI, pente), volume, atr, rsi, pivots, structure,
│                  ecart_extreme, divergence (calculs purs, testés).
└── data/
    ├── rest.rs        Historique Binance REST (klines, pagination 1000).
    ├── websocket.rs   Flux Binance (kline), reconnexion exponentielle 1→60 s.
    ├── kraken.rs      Historique OHLC + WebSocket Kraken.
    ├── coinbase.rs    Historique + WebSocket Coinbase (transactions → bougies reconstruites).
    ├── sources.rs     `Fournisseur`, `Agregateur` : fusion multi-sources des bougies.
    ├── simulation.rs  Prix fictifs déterministes.
    ├── reseau.rs      Client HTTP (timeout 30 s), proxy HTTP CONNECT, ouverture WebSocket.
    └── telegram.rs    File d'envoi Telegram, filtrage par type, message de test.
```

Dépendances principales : tokio, serde/serde_json, toml + toml_edit, eframe/egui 0.36,
chrono, clap 4, tracing (+ appender, rotation quotidienne), reqwest 0.13, tokio-tungstenite
0.30 (rustls), rfd (boîtes de dialogue), sysinfo.

## 5. Analyse technique

Pour chaque paire, sur l'historique de bougies (préchauffage 200 bougies, plafonné à 300) :

Réglages de confirmation révisés le 20/12/2026 d'après le backtest 2020-2026
(`REGLAGES_INDICATEURS.md`) ; anciennes valeurs entre parenthèses.

1. **EMA** (période 50 ; 200) des clôtures : clôture > EMA → hausse, < EMA → baisse. Historique trop court → neutre.
2. **Supertrend** (ATR 10, ×3,0 ; ×3,5, facultatif) : doit confirmer le même sens, sinon tendance **neutre**.
3. **ADX** (Wilder, période 14) : valide si ≥ seuil (22 ; 28), ou selon `adx_mode`.
4. **Volume** : volume de la bougie > multiplicateur (1,5) × SMA 20 des volumes ; **non exigé**
   par défaut (`volume_actif = false` ; exigé à l'origine).
5. **Score** : tendance non neutre = 40, +30 si ADX valide, +30 si volume valide ou non exigé ;
   neutre = 0. Alerte si score ≥ `min_score_alert` (80 → en pratique seul 100 déclenche).

- Bougie **en cours** : analyse provisoire (non stockée), rafraîchie environ toutes les 2 s.
- Bougie **clôturée** : ajoutée à l'historique, analyse officielle (`core/detection.rs`).
- **Détection précoce** (branche `alertes-precoces`) : cassure de structure (pivots), écart
  extrême (k × ATR depuis l'extrême de N bougies), divergence RSI, croisement DI. Réglages
  `[strategy.detection]` : `signaux_precoces_actifs`, `rsi_period`, `pivot_fenetre`,
  `ecart_periode`, `ecart_atr_mult`, `divergence_validite`, `min_signaux_precoces`,
  `adx_mode` (`seuil` | `di` | `pente`).
- **Niveaux** (`core/niveaux.rs`) par rapport au dernier sens confirmé : 🟢 calme, 👀 observation
  (≥ 1 signal contraire), ⚠️ vigilance (≥ `min_signaux_precoces`), 🟠 vigilance générale
  (≥ `[alertes] min_paires_diffusion` paires d'exposition, ou toutes les paires de rotation en
  baisse), 🔴 retournement confirmé (EMA + Supertrend + ADX, + volume s'il est exigé), 🔵 reprise
  confirmée (même logique à la hausse) ; ⚠️ à la hausse = 🔵 « reprise possible ».
  Seuls 🔴 et 🔵 confirmés sont des **signaux d'action** notifiés par défaut ; ⚠️ et 🟠 restent
  dans l'IHM (backtest : pas d'avantage mesurable face au hasard). Réarmement après 3 bougies.
  Messages par famille dans `core/messages.rs` (prix = clôture de la bougie, heure d'ouverture
  citée, critères de confirmation réels). Écart extrême : un seul sens par bougie.
- **Familles** (`TypePaire`) : exposition (EUR), rotation (altcoin/BTC), refuge (PAXG).
  Paires calculées `[pairs.synthetiques]` (ETHBTC, SOLBTC, XRPBTC, PAXGBTC = A ÷ B, sans volume,
  `core/synthetiques.rs`).
- Pas de notification en simulation ni en rejeu ; les backtests écrivent un rapport
  (`core/rapport.rs` : zigzag 20 %, horizon 30 bougies, délai et fausses alertes par niveau),
  suivi de la **simulation sortie/retour en quantité de crypto** (`core/portefeuille.rs` :
  sortie à 🔴, retour à 🔵, frais 0,25/0,5/1 %) et de la **comparaison de jeux de réglages**
  (`[backtest] comparer` : `ancien`, `nouveau` ou fichier au format `parametres.toml`) sur la
  période entière et en deux périodes (avant / depuis `debut_seconde_periode`, 2024-01-01).
  Mesure de référence : quantité finale de crypto (1,00 = tout garder), pas le prix en euros.
- Résultat : `SignalVisuel` (prix, score, ADX, DI+/DI−, pente, RSI, ratio volume, tendance,
  niveau et sens, tendance confirmée, vigilance générale, signaux actifs, famille, sources,
  synthétique, unité, horodatage, génération). Nouveaux champs en `#[serde(default)]`.
- IHM : quatre vues interchangeables à chaud depuis l'en-tête (retenues dans `.predict_vue`) :
  **Cockpit** (sombre, une ligne par paire), **Cartes** (claires, mini-courbe des derniers prix
  reçus), **Matrice** (une colonne par indicateur) et **Mini** (fenêtre de 380 × 680 toujours
  au premier plan). Paires regroupées par famille, description de chaque indicateur au survol,
  panneau de détail à droite (tous les indicateurs et les réglages de la paire), bandeau de
  vigilance générale, niveau et signaux dans le journal. Les réglages se déplient par
  « ⚙ Réglages » ; les flux se choisissent dans « 📡 Flux ».

Réglages par paire (`parametres.toml`, prioritaire sur `[strategy]` de `config.toml`) :
section `[defaut]` + sections `[paires.<SYMBOLE>]`, clés `timeframe`, `min_score_alert`,
`ema_period`, `use_supertrend`, `supertrend_period`, `supertrend_multiplier`, `adx_period`,
`adx_min_threshold`, `volume_actif`, `volume_sma_period`, `volume_multiplier` et les clés de
détection ci-dessus (facultatives). Depuis le 20/12/2026, `parametres.toml` ne contient plus
que `[defaut]` (1d, EMA 50, Supertrend ×3,0, ADX 22, volume non exigé) : toutes les paires le
suivent. L'ancien réglage (score 85, EMA 200, ×3,5, ADX 28, volume ×1,5) reste possible par
paire pour comparer en parallèle.

## 6. Sources de données temps réel

- Fournisseurs : Binance (kline), Kraken (OHLC), Coinbase (transactions agrégées en bougies),
  choisis dans `[data_sources].providers` et dans l'IHM (au moins un).
- Agrégation (`sources.rs`) par symbole/période/heure d'ouverture : bougie émise quand toutes
  les sources sont là, ou après 5 s si au moins deux concordent. OHLC = moyennes, volume = somme.
- Exigences par paire (`ExigencesSources`) : `[pairs.sources]` restreint les plateformes d'une
  paire, `[pairs.sources_min]` le nombre de sources concordantes (défaut 2, borné). PAXGEUR :
  Kraken seul, 1 source.
- Préchauffage REST sur chaque source attendue (200 bougies concordantes).
- Unités communes aux trois API : `1m`, `5m`, `15m`, `1h`, `1d`.
- Les backtests par période n'utilisent que Binance ; PAXGEUR y est reconstruite par
  PAXGBTC × BTCEUR, et une paire EUR absente est reconstruite par XXXBTC × BTCEUR.

## 7. Communication IHM ↔ moteur (`protocole.rs`, `ipc.rs`, `client.rs`)

- **Une connexion TCP par requête** : l'IHM écrit une ligne JSON, le moteur répond par une
  ligne JSON et ferme. Le moteur ne pousse rien ; l'IHM interroge toutes les
  `[ui].refresh_ms` (1000 ms). Serde « externally tagged ».
- Requêtes `RequeteIhm` : `LireEtat { curseur }`, `Demarrer {…}`, `Arreter { mode }`,
  `SauvegarderParametrages`, `ChoisirNotifications`, `TesterTelegram`,
  `ListerDossier { chemin }`, `FermetureIhm`.
- Réponses `ReponseMoteur` : `Etat(EtatMoteur)`, `Resultat { succes, message, generation }`
  (message rédigé pour l'utilisateur), `ContenuDossier`.
- `EtatMoteur` : instance (change au redémarrage du moteur), génération, mode, statut,
  paires, paramétrages, fournisseurs, compteur de messages, événements après le curseur
  (500 max, `suite` si d'autres attendent), ressources CPU/mémoire, notifications,
  `telegram_configure`.
- **Journal** côté moteur : 5000 événements numérotés (alertes, infos, erreurs, échecs).
- **Générations** : chaque `Demarrer`/`Arreter` incrémente la génération et vide l'état ;
  l'IHM ignore les signaux d'une génération remplacée.
- **Présence des IHM** (par IP) : « IHM connectée » à la première lecture d'une IP,
  « déconnectée » à `FermetureIhm` ou après 3 × refresh + 10 s sans lecture.
- Limites : 1 Mio par message, 10 s pour lire une requête, 32 requêtes simultanées.
- Compatibilité : champs ajoutés avec `#[serde(default)]`. Une **nouvelle variante de requête**
  n'est pas comprise par un ancien moteur → redéployer le moteur du Pi après un changement de protocole.
- **Choix du moteur dans l'IHM** : menu « 🖧 Moteur » (toujours actif) pour saisir une adresse
  ou choisir un serveur récent ; reconnexion à chaud (`ui.rs` : `menu_serveur`,
  `changer_de_serveur`). Validation et mémoire dans `src/serveurs.rs` : `.predict_connect`
  du dossier courant, 1re ligne = serveur du prochain lancement (ou `local`), puis 10 récents.
- Test manuel : `echo '{"LireEtat":{"curseur":0}}' | nc 192.168.1.128 8765`.

## 8. Notifications Telegram (`data/telegram.rs`)

- Identifiants hors dépôt : `.telegram.toml` (section `[telegram]` : `bot_token`, `chat_id`,
  `chmod 600`) à côté de `config.toml`, ou variables `PREDICT_TELEGRAM_TOKEN` /
  `PREDICT_TELEGRAM_CHAT_ID` (prioritaires). Jamais de jeton dans `config.toml` (versionné).
- Types : démarrage, arrêt, présence IHM, 🔴 retournement confirmé, 🔵 reprise confirmée,
  ⚠️ vigilance / reprise possible et 🟠 vigilance générale (ces deux derniers **désactivés par
  défaut** : information seulement) ; cochés dans l'IHM (menu « 🔔 Telegram ») et enregistrés dans
  `[telegram.notifications]` de `config.toml` du moteur (`engine_start`, `engine_stop`,
  `ui_connection`, `trend_reversal`, `trend_warning`, `trend_warning_global`, `trend_recovery`).
- File d'envoi asynchrone (32 messages) ; jeton masqué dans les journaux.
- « 📨 Envoyer un message de test » : le moteur envoie aussitôt un message, quel que soit
  le choix, et renvoie le résultat de l'API Telegram (8 s max) ; succès affiché dans l'IHM,
  échec dans la fenêtre d'erreur.

## 9. Fichiers de configuration et de données

| Fichier | Rôle | Versionné |
|---|---|---|
| `config.toml` | Paires, stratégie par défaut, réseau (`rate_limit_ms`, proxy), sources, rétention des journaux, `refresh_ms`, notifications | oui |
| `parametres.toml` | Réglages des indicateurs (Défaut + par paire), écrits par l'IHM | oui |
| `.telegram.toml` | Jeton et chat Telegram | **non** |
| `.predict_connect` | Serveurs de l'IHM : 1re ligne = moteur du prochain lancement (`IP:PORT`, nom, ou `local` pour l'app), puis serveurs récents ; écrit par le menu « 🖧 Moteur » | non |
| `predict.<date>.log`, `predict-erreur.<date>.log` | Journaux INFO / WARN+ERROR, rotation quotidienne, `retention_days` | non |
| `historique_*.json` | Bougies enregistrées par un backtest, rejouables | un exemple oui |

Recherche de `config.toml` : dossier courant, puis dossier de l'exécutable et ses parents ;
sinon configuration intégrée à la compilation. `parametres.toml` et `.telegram.toml` sont
lus à côté du `config.toml` trouvé. Les journaux sont écrits dans le **dossier courant**.

## 10. Construction, scripts et installation

- Compilation : `cargo build --release` ; tests : `cargo test` (57 tests unitaires).
- Pi 5 (compilation croisée depuis le Mac) :
  `cargo zigbuild --release --target aarch64-unknown-linux-gnu`
  → copier `target/aarch64-unknown-linux-gnu/release/predict` dans `/srv/predict/` (sous un
  autre nom puis `mv`, le binaire en cours ne peut pas être écrasé) et `./serveur.sh redemarrer`.
- `serveur.sh` (Pi) : `demarrer` (défaut), `arreter` (SIGINT, forcé après 10 s),
  `redemarrer`, `statut`, `journal`. Variables `PREDICT_BIN`, `PREDICT_LISTEN`.
  PID dans `predict-serveur.pid`, sortie dans `predict-console.log`.
- `ihm.sh` (Mac, depuis le dossier du projet) : lance l'IHM détachée, adresse via argument,
  `PREDICT_CONNECT` ou `.predict_connect`.
- **Installeur macOS** : `installeur/macos/construire.sh [--natif]` produit dans `dist/`
  (ignoré par git) `Predict.app` (binaire universel arm64 + x86_64, signature ad hoc),
  `Predict-<version>.dmg` et `Predict-<version>.pkg` (installe dans `/Applications`).
  L'app travaille dans `~/Library/Application Support/Predict/` : `config.toml` et
  `parametres.toml` y sont copiés au premier lancement ; y placer `.predict_connect`
  (`IP:PORT` ou `local`) et `.telegram.toml`. Sortie de l'IHM dans `predict-ihm.log`.
  Hors de ce Mac, Gatekeeper bloque l'app (clic droit → Ouvrir) faute de certificat Developer ID.
- `Predict IHM.app` (versionné, ancien lanceur) appelle `ihm.sh` par un chemin codé en dur
  (`/Users/dalud/DEV/predict/ihm.sh`) qui ne correspond plus au dossier du projet ; remplacé par l'installeur.

## 11. Conventions

- **Français partout** : identifiants (`bougie`, `cloture`, `parametrages`, `moteur`…),
  commentaires, messages utilisateur, journaux, documentation.
- Chaque fonction publique ou importante a un commentaire de doc avec **Entrée(s)** et **Sortie**.
- Erreurs : `Result<_, Box<dyn Error>>` ou `Result<_, String>` ; messages rédigés pour
  l'utilisateur ; jamais de jeton dans un message ou un journal.
- Écritures de fichiers de configuration atomiques (fichier temporaire + renommage),
  commentaires conservés (toml_edit).
- Tests unitaires dans chaque module (`#[cfg(test)]`) ; `cargo build` sans avertissement.
- Commits en français, à l'indicatif présent (« Ajoute… », « Permet… », « Passe… »),
  avec un corps explicatif ; travail sur branche, PR vers `master`.

## 12. Documentation existante dans le dépôt

- `FONCTIONNEMENT.md` : description détaillée des indicateurs, des modes, de la chaîne de
  traitement, de l'API Binance et de l'IHM.
- `OPTIONS_LANCEMENT.txt` : aide-mémoire des options de lancement et des scripts.
- `COMMUNICATION_IHM_MOTEUR.md` : modèle générique d'architecture IHM ↔ moteur (rédigé à
  partir d'un autre projet, NetDiskMonitor) ; Predict en applique les principes avec ses
  propres noms (`protocole.rs`, `ipc.rs`, `client.rs`).

## 13. Points d'attention et limites connues

- Aucun chiffrement ni authentification entre IHM et moteur : réseau local uniquement.
- Présence des IHM identifiée par IP : deux IHM sur la même machine comptent pour une ; une
  IHM rouverte dans le délai d'absence ne redéclenche pas « IHM connectée ».
- Avec le seuil 80 et un score par paliers (0/40/70/100), seule une note de 100 alerte.
- Les alertes provisoires (bougie en cours) peuvent disparaître à la clôture.
- Les backtests par période ne s'appuient que sur Binance (PAXGEUR reconstruite).
- Les paires calculées n'ont pas de volume et des mèches approchées.
- Les signaux précoces produisent beaucoup de fausses alertes (voir les rapports de backtest) :
  ce sont des invitations à regarder, pas des ordres ; ils ne sont plus notifiés par défaut.
- Les nouveaux réglages de confirmation (EMA 50…) passent environ trois fois plus d'ordres et
  ont été choisis sur le même échantillon (deux grands cycles) : surveiller le découpage en deux
  périodes du rapport et faire tourner les deux jeux en parallèle avant de s'y fier.
- La simulation en quantité de crypto ignore le glissement et l'écart entre EURC et l'euro ;
  les paires de rotation et PAXG n'y ont qu'une valeur indicative.
- Le mode console envoie lui aussi « Moteur démarré / arrêté » si Telegram est configuré.
- Toute évolution du protocole impose de redéployer à la fois le moteur (Pi) et l'IHM (Mac).
