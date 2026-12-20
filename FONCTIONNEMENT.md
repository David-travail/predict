# Détecteur de tendances crypto H24 – Fonctionnement

Résumé reconstruit à partir du code source (`src/`) et de `config.toml`.
L'historique des conversations précédentes n'étant pas accessible, le code fait foi.

## 1. Indicateurs

Valeurs par défaut (`config.toml` et `parametres.toml`, révisées le 20/12/2026 d'après le backtest 2020-2026, voir `REGLAGES_INDICATEURS.md`) : unité `1d`, EMA 50 + Supertrend 10 ×3,0, ADX 14 / seuil 22 (mode `seuil`), volume **non exigé** (`volume_actif = false`, SMA 20 / ×1,5 s'il est réactivé), score minimal d'alerte 80. Ancien réglage, encore sélectionnable par paire : EMA 200, Supertrend ×3,5, ADX 28, volume ×1,5 exigé.

### EMA (`indicators/ema.rs`) – filtre de tendance de fond
- Moyenne mobile exponentielle des **clôtures**, période `ema_period` (50 ; 200 à l'origine, jugée trop lente).
- Amorçage : première valeur = SMA des N premières clôtures ; ensuite `EMA = (prix − EMA_préc) × k + EMA_préc`, avec `k = 2 / (période + 1)`.
- Retourne `None` s'il y a moins de N bougies → tendance neutre.
- **Condition** : clôture > EMA → hausse ; clôture < EMA → baisse.

### Supertrend (`indicators/supertrend.rs`) – confirmation de tendance
- Actif si `use_supertrend = true`. Paramètres `supertrend_period` (10) et `supertrend_multiplier` (3,0 ; 3,5 à l'origine), modifiables dans `config.toml` et dans l'IHM (« ATR période » et « × », actifs si la case Supertrend est cochée ; appliqués par « Appliquer »).
- True Range = max(haut−bas, |haut−clôture_préc|, |bas−clôture_préc|) ; ATR lissé de Wilder (amorcé par la moyenne des 10 premiers TR).
- Pour chaque bougie : milieu = (haut+bas)/2 ; bande haute = milieu + 3×ATR ; bande basse = milieu − 3×ATR.
  Une bande ne s'éloigne du prix que si la clôture précédente l'a franchie (sinon elle est conservée).
- Bascule : haussier → baissier si clôture < bande basse ; baissier → haussier si clôture > bande haute. Départ en haussier.
- Retourne `true` si la dernière bougie est haussière ; `None` (traité comme `false`) si < 11 bougies.

### ADX (`indicators/adx.rs`) – force de la tendance (pas son sens)
- Lissage de Wilder, période `adx.period` (14). Nécessite ≥ 2×période bougies, sinon `None` → ADX = 0.
- Par bougie : TR, +DM (haut − haut_préc) et −DM (bas_préc − bas), seul le mouvement dominant et positif est retenu.
- Les 14 premières valeurs sont sommées ; ensuite `lissé = lissé − lissé/14 + valeur`.
- `+DI = 100 × +DM_lissé / TR_lissé`, `−DI` idem, `DX = 100 × |+DI − −DI| / (+DI + −DI)`.
- ADX = moyenne des 14 premiers DX, puis `ADX = (ADX_préc × 13 + DX) / 14`.
- **Condition** : `ADX ≥ min_threshold` (22 ; 28 à l'origine), ou selon `adx_mode` (voir plus bas).

### Volume (`indicators/volume.rs`) – confirmation par cassure de volume
- `SMA` = moyenne des `sma_period` (20) derniers volumes (la bougie analysée est incluse dans la série).
- `ratio = volume_bougie / SMA` (affiché « Vol Ratio »). SMA nulle : ratio = ∞ si volume > 0, sinon 0.
- **Condition** : `volume_bougie > multiplier × SMA` (1,5 × SMA). Sans SMA calculable : `false`, ratio 0.
- **Désactivable** : `volume_actif` (`parametres.toml`) / `active` (`[strategy.volume]` de `config.toml`), case « Volume » dans l'IHM. Désactivé (défaut depuis le 20/12/2026 : le filtre ×1,5 était le plus pénalisant du backtest), la confirmation ne l'exige plus et le score le compte comme acquis ; l'IHM affiche « non exigé ». Absent d'un ancien fichier : activé, comme avant.

### Score (`core/scoring.rs`) – 0 à 100
| Élément | Points |
|---|---|
| Tendance de fond haussière **ou baissière** (EMA, et Supertrend de même sens si activé) | 40 |
| ADX ≥ seuil | +30 |
| Volume en cassure (ou critère volume désactivé) | +30 |

- **Tendance neutre ⇒ score = 0** (ADX et volume ne comptent pas). Le sens (hausse/baisse) de l'alerte est affiché dans l'IHM et en console.
- Valeurs possibles : 0, 40, 70, 100. **Alerte** si `score ≥ min_score_alert` (80 par défaut ⇒ en pratique seul 100 déclenche une alerte).
- Le seuil est réglable à chaud dans l'IHM (curseur « Seuil d'alerte »).

### Indicateurs de détection précoce (`indicators/`)
Ils réagissent avant la confirmation (EMA, Supertrend, ADX, volume, réputés lents) et alimentent les niveaux d'alerte. Réglages dans `[strategy.detection]` de `config.toml` ou dans `parametres.toml`, modifiables dans l'IHM (survol de chaque champ = description).
- **ATR** (`atr.rs`) : amplitude moyenne d'une bougie (vrai intervalle lissé de Wilder), utilisée par l'écart extrême.
- **RSI** (`rsi.rs`, `rsi_period` 14) : vitesse des variations, 0 à 100 (> 70 suracheté, < 30 survendu).
- **Pivots** (`pivots.rs`, `pivot_fenetre` 5) : plus hauts / plus bas locaux, connus `pivot_fenetre` bougies après coup.
- **Cassure de structure** (`structure.rs`) : clôture sous le dernier plus bas local (baisse) ou au-dessus du dernier plus haut local (hausse).
- **Écart extrême** (`ecart_extreme.rs`, `ecart_periode` 22, `ecart_atr_mult` 3,0) : clôture à plus de k × ATR du plus haut (baisse) ou du plus bas (hausse) des N dernières bougies (chandelier ; l'ATR a la même période N). Après un grand aller-retour dans la fenêtre, les deux seuils peuvent être franchis à la fois : un seul sens est alors retenu, celui du mouvement parti de l'extrême le plus récent (`EcartExtreme::sens`).
- **Divergence RSI** (`divergence.rs`) : le prix fait un plus haut plus haut mais le RSI un plus haut plus bas (baisse), ou l'inverse sur les creux ; valable `divergence_validite` (10) bougies.
- **Croisement DI** (`adx.rs`, `calculer_adx_detaille`) : DI− passe au-dessus de DI+ (baisse) ou l'inverse ; valable `divergence_validite` bougies. La pente de l'ADX sur 3 bougies est aussi calculée.
- **Critère ADX de la confirmation** (`adx_mode`) : `seuil` (ADX ≥ seuil, historique), `di` (et DI du sens de la tendance dominant), `pente` (ADX en hausse, même sous le seuil).
- `signaux_precoces_actifs = false` revient au comportement d'origine (retournements confirmés seuls).

### Niveaux d'alerte (`core/niveaux.rs`, `core/detection.rs`)
Chaque bougie clôturée est analysée (`detection::analyser`) puis classée, par rapport au dernier sens **confirmé** de la paire :

| Niveau | Condition | Telegram |
|---|---|---|
| 🟢 Calme | aucun signal précoce contraire à la tendance confirmée | – |
| 👀 Observation | au moins un signal précoce contraire | – |
| ⚠️ Vigilance (🔵 « reprise possible » si hausse) | au moins `min_signaux_precoces` (2) signaux de même sens | `trend_warning` (**désactivé par défaut**) |
| 🟠 Vigilance générale | au moins `[alertes] min_paires_diffusion` (3) paires d'exposition en vigilance dans le même sens, ou toutes les paires de rotation en baisse | `trend_warning_global` (**désactivé par défaut**) |
| 🔴 Retournement confirmé | EMA, Supertrend, ADX (selon `adx_mode`) et volume (s'il est exigé) réunis à la baisse, après une tendance confirmée haussière (ou aucune) | `trend_reversal` |
| 🔵 Reprise confirmée | même logique à la hausse | `trend_recovery` |

- **Signaux d'action : 🔴 et 🔵 confirmés seulement.** À 30 jours, une baisse suit 72 % des 🔴 et une hausse 72 % des 🔵, contre 55 % après ⚠️ et 63 % après 🟠 (environ 50 % au hasard). Les niveaux précoces restent affichés dans l'IHM comme information ; leurs messages le disent.
- Anti-répétition : une notification par paire, niveau et sens ; renotifiée seulement après 3 bougies sans ce niveau (`BOUGIES_REARMEMENT`) ou après un changement de niveau. Jamais de notification pour 🟢 Calme (journalisé seulement en mode débogage).
- Horodatage : le message cite le prix de **clôture** de la bougie et l'heure d'**ouverture** de cette bougie (« clôture de la bougie 1d ouverte le … »), puis l'heure d'émission (en rejeu : la clôture de la bougie, soit 24 h après l'ouverture en 1d). La ligne « Confirmation » donne les critères réellement exigés (ex. « EMA 50 + Supertrend ×3.0 + ADX ≥ 22 (volume ignoré) »).
- Messages rédigés par famille (`core/messages.rs`) : « BTC bascule à la baisse », « ETH faiblit face au BTC », « L'or prend le dessus sur le BTC », avec une piste (EURC, PAXG, BTC).
- Pas de notification en simulation ni en rejeu.

### Familles de paires et paires calculées (`[pairs]` de `config.toml`)
- **Exposition** (défaut) : prix en euros (BTCEUR, ETHEUR, SOLEUR, XRPEUR).
- **Rotation** : altcoin / BTC (ETHBTC, SOLBTC, XRPBTC) — l'altcoin fait-il mieux que le BTC ?
- **Refuge** : or tokenisé (PAXGEUR, PAXGBTC) — l'or prend-il le dessus ?
- `[pairs.types]` donne la famille d'une paire réelle ; `[pairs.sources]` les plateformes interrogées pour elle ; `[pairs.sources_min]` le nombre de sources concordantes exigé (défaut 2, borné au nombre de plateformes). PAXGEUR n'est cotée que sur **Kraken** : `sources = ["kraken"]`, `sources_min = 1`.
- `[pairs.synthetiques.<SYMBOLE>]` (`numerateur`, `denominateur`, `type`) : paire **calculée** dans le moteur (`core/synthetiques.rs`), bougie par bougie à la même heure d'ouverture : clôture = clôture A / clôture B. Approximation : haut et bas estimés, **pas de volume** (affiché « n/a » : la confirmation s'en passe, le score plafonne à 70). Les deux composantes doivent avoir la même période.
- Backtests (Binance seul) : PAXG/EUR n'y existant pas, PAXGEUR est **reconstruite** par PAXGBTC × BTCEUR (`telecharger_binance`).

### Rapport de backtest (`core/rapport.rs`)
Chaque test sur période ou fichier écrit `rapport_<...>.txt` à côté de l'historique :
- retournements majeurs = zigzag de 20 % sur les clôtures ;
- pour chacun et pour chaque niveau (vigilance, vigilance générale, confirmation) : délai en bougies de la première alerte dans le sens du mouvement (au plus 30 bougies avant l'extrême) et mouvement déjà fait à l'alerte ;
- fausses alertes : apparition d'un niveau non suivie d'un mouvement de 20 % dans les 30 bougies ;
- tableau récapitulatif par paire ;
- **simulation sortie/retour en quantité de crypto** (`core/portefeuille.rs`) : sortie à chaque 🔴, retour à chaque 🔵, au prix de clôture, frais par ordre (0,25 %, puis 0,5 % et 1 %). Départ aligné sur le signal en vigueur (investi sauf si la dernière confirmation est baissière). Par paire : quantité finale (1,00 = tout garder), creux maximal du portefeuille (dans la monnaie de cotation), nombre d'ordres, cycles gagnants, variation du prix, et résultat sur chaque période ; moyenne géométrique des paires d'exposition. Les confirmations sont recalculées sur une fenêtre de 300 bougies, comme en temps réel ;
- **comparaison de jeux de réglages** : le réglage de la session puis ceux de `[backtest] comparer` (`ancien`, `nouveau`, ou chemin d'un fichier au format `parametres.toml`), côte à côte, avec un découpage en deux périodes (`debut_seconde_periode`, défaut 2024-01-01) pour repérer le surajustement.
- Section `[backtest]` de `config.toml` : `frais_pourcent`, `comparer`, `seuil_retournement` (20 %), `horizon` (30 bougies), `debut_seconde_periode`.

## 2. Fonctionnement de l'application

### Architecture
- `predict --serve` lance le moteur Tokio et son serveur de contrôle réseau dans la console ; l'IHM lancée séparément se connecte au moteur (`predict` par défaut sur `127.0.0.1:8765`, ou `predict --connect <IP>:8765`). Le serveur écoute par défaut sur `0.0.0.0:8765` ; `--listen` permet de choisir une autre adresse. L'IHM peut changer de mode et arrêter/redémarrer le traitement. Fermer ou perdre l'IHM ne coupe pas le moteur ; seul `Ctrl+C` dans la console du serveur l'arrête.
- `predict --local` lance le moteur et l'IHM ensemble dans le même processus, sans serveur réseau ; fermer la fenêtre de l'IHM arrête également le moteur.
- Les notifications Telegram sont facultatives et se configurent dans la section `[telegram]` de `config.toml`. Renseigner ensemble `bot_token` et `chat_id` pour les activer ; les laisser vides pour les désactiver. À chaque démarrage ou lancement d'un nouveau mode, le moteur indique le mode choisi (temps réel, simulation, rejeu par période ou rejeu de fichier). À l'arrêt normal du processus moteur, Telegram reçoit également une notification d'arrêt ; l'application attend le traitement de ce message avant de fermer la file d'envoi. Une IHM authentifiée qui se connecte au serveur et toute déconnexion ultérieure donnent également lieu à une notification. En temps réel, un message est envoyé lors de chaque retournement confirmé d'une tendance haussière vers baissière, ou inversement, à la clôture d'une bougie. Le suivi est indépendant pour chaque crypto et utilise ses réglages effectifs (EMA, Supertrend et éventuelles surcharges). Une tendance neutre ne déclenche pas d'alerte et ne réinitialise pas la dernière direction connue. Aucun retournement Telegram n'est envoyé pour les analyses provisoires, les simulations ou les rejeux historiques ; les alertes de rejeu restent disponibles dans le journal inférieur de l'IHM. Le jeton du bot est masqué dans les logs. Les erreurs d'envoi sont consignées dans `predict-erreur.<date>.log` ; si la réponse HTTP n'est pas au format Telegram, un extrait du corps reçu est ajouté au diagnostic (jeton masqué et séquences ANSI retirées).

```toml
[telegram]
bot_token = "jeton fourni par BotFather"
chat_id = "identifiant de la conversation"
```

Le fichier de configuration pouvant contenir le secret du bot, ne pas versionner un jeton réel.

Chaque type de notification (démarrage, arrêt, connexion/déconnexion des IHM, retournements de tendance) se coche dans l'IHM, menu « 🔔 Telegram » de la barre supérieure. Le choix est envoyé au moteur (requête `ChoisirNotifications`), appliqué aussitôt et enregistré dans la section `[telegram.notifications]` du `config.toml` du moteur (réécrite avec `toml_edit` : commentaires et reste du fichier conservés, écriture atomique). Section ou clé absente : la notification est envoyée. Si le moteur tourne sur sa configuration intégrée (pas de `config.toml`), le choix s'applique jusqu'à son arrêt et l'IHM signale qu'il n'a pas pu être enregistré.

Le même menu propose « 📨 Envoyer un message de test » (requête `TesterTelegram`) : le moteur envoie aussitôt un message, même si toutes les cases sont décochées, et attend la réponse de l'API Telegram (8 s au plus). En cas de succès, l'IHM affiche « Message Telegram de test envoyé. » ; sinon, la fenêtre d'erreur indique la cause (Telegram non configuré sur le moteur, jeton ou chat refusé, API injoignable).

```toml
[telegram.notifications]
engine_start = true    # « Moteur démarré »
engine_stop = true     # « Moteur arrêté »
ui_connection = true   # connexion / déconnexion des IHM (mode --serve)
trend_reversal = true  # retournements de tendance en temps réel
```

- **Connexion moteur–IHM** (contrat : `src/protocole.rs`, serveur : `src/ipc.rs`, client : `src/client.rs` ; modèle détaillé dans `COMMUNICATION_IHM_MOTEUR.md`) :
  1. Démarrer le moteur avec `predict --serve`, puis lancer l'IHM avec `predict` (moteur local) ou `predict --connect <IP>:8765`. Pas d'authentification ni de chiffrement : réservé à un réseau local de confiance.
  2. Le moteur est autonome : il analyse en permanence et tient en mémoire un instantané (mode, génération, statut, dernier signal de chaque paire, compteur de messages, occupation CPU/mémoire) et un journal plafonné à 5000 événements numérotés (alertes, infos, erreurs de source, échecs).
  3. Chaque échange est une connexion TCP courte : l'IHM envoie une ligne JSON, le moteur répond par une ligne JSON puis ferme. Requêtes : `LireEtat { curseur }`, `Demarrer`, `Arreter { mode }`, `SauvegarderParametrages`, `ChoisirNotifications`, `TesterTelegram`, `ListerDossier { chemin }`, `FermetureIhm`. Message limité à 1 Mio, requête lue en 10 s au plus, 32 requêtes simultanées au plus.
  4. L'IHM lit l'état toutes les `[ui].refresh_ms` (1 s par défaut). La réponse contient les événements de numéro supérieur au curseur, 500 au plus ; s'il en reste, l'IHM relit aussitôt. Un identifiant d'instance tiré au démarrage du moteur permet à l'IHM de détecter un redémarrage et de tout relire.
  5. Le moteur attribue la génération : chaque `Demarrer` ou `Arreter` l'incrémente et vide paires, journal et compteurs. L'IHM ignore les états d'une génération qu'elle a remplacée et adopte celle lancée par une autre IHM.
  6. **Choix du moteur depuis l'IHM** : le menu « 🖧 Moteur : <adresse> » de la barre supérieure (pastille verte = connecté, rouge = perdu, grise = jamais joint) reste utilisable même sans moteur. On y saisit une adresse (`IP:port`, nom d'hôte, port 8765 par défaut) ou on choisit un serveur récent ; l'IHM quitte le moteur courant (`FermetureIhm`), vide l'affichage et reprend les réglages du nouveau moteur dès son premier état. Les serveurs utilisés sont retenus dans `.predict_connect` du dossier courant de l'IHM (1re ligne : serveur du prochain lancement, ou `local` pour les lanceurs ; lignes suivantes : 10 serveurs récents au plus). Sans `--connect`, l'IHM démarre sur ce dernier serveur. En mode `--local`, la liste propose aussi « Moteur local ».
  7. La fenêtre de l'IHM s'ouvre même si le moteur ne répond pas ; les commandes restent grisées et un bandeau indique la nouvelle tentative. Elle se reconnecte seule quand le moteur revient. Le moteur continue de tourner quand l'IHM se ferme.
  8. « 📂 Parcourir… » (test par fichier) liste les dossiers et fichiers `.json` **de la machine du moteur**, car c'est lui qui lit le fichier.
  9. Présence des IHM (journal et Telegram en mode `--serve`) : « IHM connectée » à la première lecture d'une adresse IP, « IHM déconnectée » à sa fermeture ou après 3 × `refresh_ms` + 10 s sans lecture. Deux IHM sur une même machine comptent pour une.
  10. Test manuel : `echo '{"LireEtat":{"curseur":0}}' | nc 127.0.0.1 8765`.
- En mode `predict --local`, l'IHM passe par le même protocole, vers un serveur interne écoutant sur `127.0.0.1` (port libre choisi au lancement).
- **Réglages des indicateurs** : un réglage **Défaut** et, si besoin, un réglage **propre** à chaque paire (marqué ★). Une paire sans réglage propre suit le Défaut : modifier le Défaut la modifie aussi. Modifier les réglages d'une paire (barre « Réglages » ou carte de la paire) lui crée un réglage propre ; « ↺ Revenir au défaut » le supprime.
- **Copier des réglages** : « 📋 Copier » mémorise les réglages affichés (Défaut ou paire), « 📥 Coller » les applique à la paire sélectionnée ou à la carte où l'on clique ; « ⇉ Copier vers… » les copie en une fois vers les paires cochées. Les copies sont indépendantes de leur source. « ✔ Appliquer » relance l'analyse avec les réglages modifiés.
- **Sauvegarder** : « 💾 Sauvegarder » écrit les réglages dans `parametres.toml` à côté de `config.toml`, sur la machine du moteur (modes `--serve` et `--local`), sans interrompre l'analyse en cours. Un astérisque et « ● modifications non sauvegardées » signalent des changements non enregistrés. Le fichier est rechargé au démarrage et prime sur `[strategy]` de `config.toml`.
- **Format de `parametres.toml`** : une section plate `[defaut]` et une section `[paires.<SYMBOLE>]` par paire ayant un réglage propre, avec les clés `timeframe`, `min_score_alert`, `ema_period`, `use_supertrend`, `supertrend_period`, `supertrend_multiplier`, `adx_period`, `adx_min_threshold`, `adx_mode`, `volume_actif`, `volume_sma_period`, `volume_multiplier`, et celles de la détection (`signaux_precoces_actifs`, `rsi_period`, `pivot_fenetre`, `ecart_periode`, `ecart_atr_mult`, `divergence_validite`, `min_signaux_precoces`) ; les clés ajoutées depuis sont facultatives (anciens fichiers lus sans erreur). Copier une paire à la main = dupliquer sa section et changer le symbole ; supprimer la section = revenir au Défaut. Une clé inconnue ou une valeur invalide fait ignorer le fichier (erreur dans `predict-erreur.<date>.log`). L'ancien format (`[strategy]`, `[groups]`, `[overrides]`) est encore lu et converti à la prochaine sauvegarde.
- `predict --console` reste disponible pour une analyse console autonome (sans serveur ni IHM).
- Les signaux et statuts du moteur sont transmis à l'IHM ; les erreurs des sources sont journalisées et affichées dans une boîte de dialogue ; la barre d'état du temps réel n'affiche que les noms des flux actifs.
- Les messages de niveau INFO sont affichés sur la sortie standard et enregistrés dans `predict.<date>.log`. Les avertissements (WARN) et erreurs (ERROR) sont affichés sur la sortie d'erreur et enregistrés dans `predict-erreur.<date>.log`. La rotation se fait quotidiennement pendant l'exécution ; les deux journaux sont conservés pendant la durée réglée par `[logs].retention_days` dans `config.toml` (7 jours par défaut). Les séquences ANSI de couleur sont désactivées. Les fichiers sont créés dans le dossier de lancement de l'application.
- Modes : **temps-reel** (sources activées dans `[data_sources]` : Binance, Kraken et Coinbase), **simulation** (prix fictifs), **periode** (backtest téléchargé depuis Binance, sauvegardé dans `historique_<début>_<fin>.json`), **fichier** (rejeu d'un JSON). L'unité de temps des bougies (`timeframes.execution`, 1d par défaut) est modifiable dans l'IHM (liste « Période » : 1m … 1d, prise en compte par « Appliquer »). Proxy HTTP possible (`[network] proxy`), délai minimal entre appels REST `rate_limit_ms` (200 ms).

### Sources de données en temps réel

Les trois fournisseurs sont activés par défaut. En mode Temps réel, les cases à cocher « Flux de données » permettent de choisir les sources ; chaque changement relance la connexion avec la sélection. Il faut garder au moins un fournisseur actif. La sélection initiale se règle aussi dans `config.toml` :

```toml
[data_sources]
providers = ["binance", "kraken", "coinbase"]
```

Les bougies sont ramenées au symbole interne (par exemple `BTCEUR`) puis rapprochées par symbole, période et heure d'ouverture. Une bougie est agrégée dès que toutes les sources sélectionnées sont présentes, ou après 5 secondes si au moins deux sources concordent. Avec une seule source sélectionnée, ses bougies sont utilisées telles quelles. Ouverture, haut, bas et clôture sont les moyennes arithmétiques des sources reçues ; le volume est leur somme. Les mises à jour de sources supplémentaires sont intégrées tant que la bougie n'est pas clôturée. Si plusieurs sources sont sélectionnées, le démarrage requiert assez d'historique commun depuis au moins deux d'entre elles.

Coinbase publie des transactions ; l'application reconstruit les bougies sur l'unité de temps configurée. Kraken publie ses bougies OHLC et Binance ses kline. Le préchauffage REST est téléchargé sur chaque source et la bougie courante est amorcée avec les valeurs REST avant le branchement des WebSockets ; les backtests par période restent actuellement basés sur Binance. Les trois API couvrent en commun `1m`, `5m`, `15m`, `1h` et `1d`. Les autres périodes dépendent des intervalles offerts par les fournisseurs ; le préchauffage doit obtenir 200 bougies concordantes sur au moins deux sources, sinon le démarrage échoue explicitement.

### Rejeu d'un historique

- **Fichier local** : sélectionner un fichier JSON contenant une liste de bougies (`symbole`, `unite_temps`, `instant_ouverture`, `ouverture`, `haut`, `bas`, `cloture`, `volume`, `cloturee`). Choisir également les paires à jouer ; chacune doit être présente dans le fichier. Les bougies des autres paires sont ignorées. Un fichier vide, illisible, mal formé ou ne contenant pas une paire sélectionnée provoque une erreur explicite.
- Le moteur force toutes les bougies retenues à l'état clôturé, les trie par heure d'ouverture et les traite une par une, sans délai entre elles. Chaque paire dispose de son propre historique cumulatif, initialement vide ; la bougie traitée y est ajoutée avant le calcul des indicateurs. Cet historique est limité aux 300 dernières bougies.
- À chaque étape, le score et le signal sont calculés avec les paramétrages actifs. L'IHM reçoit les signaux et ajoute les alertes à son journal ; leur horodatage correspond à l'heure d'ouverture de la bougie, affichée dans le fuseau local. La console du mode backtest n'affiche que les alertes. À la fin, un statut indique le nombre de bougies analysées et d'alertes détectées.
- **Backtest par période** : les bougies de la période choisie sont également rejouées chronologiquement, mais les 200 bougies précédant le début sont chargées séparément pour amorcer les indicateurs ; elles ne sont pas comptées parmi les bougies rejouées. Le fichier `historique_<début>_<fin>.json` sauvegardé contient le préchauffage suivi des bougies de la période. Si ce fichier est ensuite ouvert en mode « Fichier local », toutes ses bougies — préchauffage compris — seront rejouées depuis un historique vide.

### Messages de l'API Binance

**REST – historique Binance** : `GET https://api.binance.com/api/v3/klines?symbol=…&interval=1h&limit=…[&startTime=…&endTime=…]`
- Réponse : tableau de tableaux `[ouverture_ms, "open", "high", "low", "close", "volume", clôture_ms, …]` (≥ 7 champs ; prix et volume sont des chaînes).
- Convertie en `Bougie` ; `cloturee = (instant de clôture < maintenant)`.
- Limite 1000 bougies par appel ; une plage longue est paginée (curseur = dernière ouverture + 1 ms).
- Au démarrage en temps réel : **200 bougies de préchauffage** par paire (nécessaires à l'EMA 200 et à l'ADX), seules les bougies clôturées sont gardées.

**WebSocket Binance – temps réel** : `wss://stream.binance.com:443/stream?streams=btceur@kline_1h/ethusdt@kline_1h/…` (flux combiné, un flux par paire).
- Message : `{"stream":"btceur@kline_1h","data":{"e":"kline","s":"BTCEUR","k":{"t":…,"s":…,"i":"1h","o":…,"h":…,"l":…,"c":…,"v":…,"x":true|false}}}`.
- `e != "kline"` : ignoré. `k.x` = `true` → bougie **clôturée** ; `false` → bougie **en cours** (mise à jour environ toutes les 2 s).
- Ping serveur (toutes les 20 s) → Pong ; plus de 60 s sans message → connexion jugée morte.
- Reconnexion automatique avec délai exponentiel 1 s, 2 s, 4 s … plafonné à 60 s (remis à 1 s après une connexion réussie).

### Calcul à chaque heure (bougie 1h)
1. **Démarrage** : téléchargement REST de 200 bougies clôturées par paire ; calcul et affichage immédiat du dernier signal de chaque paire (sans alerte).
2. **Bougie en cours** (`x = false`) : analyse **provisoire** sur `historique + bougie courante` (non stockée). Affichage rafraîchi toutes les ~2 s, horodatage = heure locale `HH:MM:SS`.
3. **Clôture de l'heure** (`x = true`) : la bougie est ajoutée à l'historique (plafonné à 300 bougies, la plus ancienne est retirée), puis l'analyse est recalculée sur cette série. En temps réel, le moteur compare la tendance directionnelle obtenue à la dernière tendance non neutre connue de cette même crypto ; un passage hausse↔baisse produit une notification Telegram. L'état de chaque paire est indépendant, amorcé par l'historique de préchauffage et calculé avec ses réglages effectifs. Les rejeux n'envoient pas de notifications Telegram.
4. **Pour chaque analyse** (`construire_signal`) :
   - EMA 200 des clôtures → `clôture > EMA` (hausse) ou `clôture < EMA` (baisse) ;
   - si Supertrend activé : il doit confirmer le même sens (haussier pour une hausse, baissier pour une baisse), sinon tendance neutre → `tendance` (Haussière / Baissière / Neutre) ;
   - ADX 14 sur les bougies (haut/bas/clôture) → `adx_valide` ;
   - SMA 20 du volume et ratio → `volume_valide` ;
   - score = 40 / +30 / +30 ; `est_alerte = score ≥ seuil`.
5. **Résultat** : `SignalVisuel` (symbole, prix, prix précédent, score, ADX, ratio volume, drapeaux macro/ADX/volume, alerte, horodatage) envoyé à l'IHM. Une alerte est ajoutée au journal (5000 max, cliquable pour revoir ses données). Le menu « Types » du journal choisit les types d'alerte affichés (retournement, reprise confirmée, vigilance générale, vigilance baisse, reprise possible, observation, score) et les retient dans `.predict_filtre_alertes` ; le bouton « Copier » met les alertes affichées dans le presse-papiers, une par ligne, colonnes séparées par des tabulations et, en console, tracée par `🚨 ALERTE | Symbole | Score | Prix | ADX | Vol Ratio` (sinon `📊 ANALYSE`).
6. **Backtest** (periode/fichier) : bougies triées chronologiquement, toutes paires confondues, toutes considérées clôturées ; horodatage = heure d'ouverture de la bougie (`JJ/MM HH:MM`) ; fin par `✅ Test terminé … N bougies analysées, X alertes`.

Remarque : la décision d'alerte « officielle » correspond à la bougie clôturée ; les analyses provisoires en cours d'heure peuvent déclencher une alerte qui disparaît si la bougie se termine autrement.

## 3. Réception et traitement des messages (chaîne complète)

```
Binance WebSocket ──► ecouter_flux_temps_reel ──canal Bougie (100)──► traiter_flux
                                                                          │
                                                              traiter_bougie / construire_signal
                                                                          │
IHM egui (update) ◄──canal SignalVisuel (256)────────────────────────────┘
```

### Étape 1 – Réception (`data/websocket.rs`)
1. Connexion à `wss://stream.binance.com:443/stream?streams=<paire>@kline_1h/...` (directe, ou via tunnel HTTP `CONNECT` si un proxy est configuré).
2. Boucle de lecture avec délai d'inactivité de 60 s :
   - `Text` → `analyser_message` ;
   - `Ping` → réponse `Pong` ;
   - `Close` ou erreur ou silence > 60 s → connexion abandonnée puis reconnexion (1 s, 2 s, 4 s … 60 s max).
3. `analyser_message` : JSON → enveloppe `data` → ignoré si `e != "kline"` → lecture des champs `s, i, t, o, h, l, c, v, x` (prix/volume en chaînes converties en `f64`). Un message mal formé est ignoré avec un avertissement (le flux continue).
4. La `Bougie` (clôturée ou non) est envoyée dans le canal vers le moteur. Si le récepteur est fermé, l'écoute s'arrête.

### Étape 2 – Traitement (`main.rs`, `traiter_bougie`)
1. L'historique de la paire est retrouvé par symbole (majuscules). Symbole inconnu : message ignoré.
2. **Bougie clôturée** : ajoutée à l'historique (max 300 bougies), analyse sur cet historique.
   **Bougie en cours** : analyse sur une copie `historique + bougie`, sans modifier l'historique.
3. `construire_signal` calcule EMA / Supertrend / ADX / volume, le score et l'alerte (voir §1) et fabrique un `SignalVisuel`.
4. Le signal est envoyé à l'IHM. En mode `--local`, fermer l'IHM arrête également le moteur ; en mode serveur `--serve`, la fermeture de l'IHM distante ne coupe pas le traitement.

### Étape 3 – Affichage (`ui.rs`, `update`, rappelée en continu)
1. Les signaux sont lus dans le canal ; ceux dont la `generation` ne correspond pas à la session courante (ancien mode) sont jetés.
2. **Indicateur de réception** (modes Temps Réel et Simulation, barre supérieure) : à chaque signal reçu après l'ouverture du flux (statut commençant par 🔴 ou 🟡), le compteur de messages augmente et l'heure du dernier message est mémorisée. Couleur du point :
   - gris : aucun message encore reçu ;
   - vert : dernier message < 10 s ;
   - jaune : entre 10 et 59 s ;
   - rouge : ≥ 60 s (flux probablement coupé, reconnexion en cours).
   Le compteur est remis à zéro à chaque changement de mode. Il compte les signaux traités, pas les messages WebSocket bruts (les événements ignorés ne le font pas avancer).
3. Le signal remplace la dernière valeur de la paire ; s'il est une alerte, il est inséré en tête du journal (5000 max).
4. Les statuts d'exécution et notifications d'erreur arrivent par un canal séparé. Les erreurs des sources sont journalisées (`warn`/`error`) et présentées dans une boîte de dialogue ; la barre d'état en direct conserve uniquement les noms des flux actifs. Les statuts normaux restent affichés dans la barre d'état.
