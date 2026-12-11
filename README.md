# DiskScope

**CrystalDiskInfo pour Linux, en terminal.** DiskScope surveille la santé de vos
disques (SMART), garde un historique local, lève des alertes contextualisées et
propose une interface interactive (TUI) ainsi qu'une CLI scriptable.

Dépôt : <https://github.com/AstolfoHC/DiskScope>

```
 DiskScope v0.1.0 · aoi                    auto 5s

┌ Disks 3/3 · filter: all ───────────┐  ┌ /dev/nvme0n1 ──────────────────┐
│ ▶ ● OK    /dev/nvme0n1   38°C      │  │ 1 Overview  2 Attributes       │
│   ▲ WARN  /dev/sda       47°C      │  │ 3 History   4 Alerts           │
│   ● OK    /dev/sdb       38°C      │  │ 5 Theme                        │
└────────────────────────────────────┘  │                                │
                                        │ Health: ● OK                   │
                                        │ Temperature: 38 °C             │
                                        │ SSD Lifetime Remaining: 96%    │
                                        │ SSD Wear Consumed: 4%          │
                                        └────────────────────────────────┘

 q quit  ? help  m mascot  t theme  b bg  r refresh  f filter
```

## Sommaire

- [Qu'est-ce que DiskScope ?](#quest-ce-que-diskscope-)
- [Vocabulaire utile](#vocabulaire-utile)
- [Fonctionnalités](#fonctionnalités)
- [Ce que DiskScope ne fait pas](#ce-que-diskscope-ne-fait-pas)
- [Compatibilité](#compatibilité)
- [Installation](#installation)
- [Mise à jour](#mise-à-jour)
- [Nettoyage et désinstallation](#nettoyage-et-désinstallation)
- [Démarrage rapide](#démarrage-rapide)
- [Utilisation de la CLI](#utilisation-de-la-cli)
- [Utilisation de la TUI](#utilisation-de-la-tui)
- [Configuration](#configuration)
- [Permissions](#permissions)
- [Comprendre les données SMART](#comprendre-les-données-smart)
- [Historique et alertes](#historique-et-alertes)
- [Sortie JSON](#sortie-json)
- [Dépannage](#dépannage)
- [FAQ](#faq)
- [Développement](#développement)
- [Limites connues](#limites-connues)
- [Licence](#licence)

## Qu'est-ce que DiskScope ?

DiskScope est un outil en ligne de commande pour **Linux**. Il interroge les
disques (HDD, SSD SATA, NVMe, SAS, USB quand le contrôleur le permet) et
affiche les informations de santé que les disques savent rapporter : température,
heures de fonctionnement, secteurs défectueux, usure des SSD, erreurs, etc.

Il existe deux façons de l'utiliser :

- **la TUI** : une interface plein écran dans le terminal, navigable au clavier ;
- **la CLI** : des commandes simples, avec sortie texte ou JSON, utilisables
  dans des scripts ou sur un serveur sans interface graphique.

DiskScope est **strictement en lecture seule** vis-à-vis des disques : il ne
formate pas, n'écrit pas, ne change pas le firmware et ne modifie pas la
configuration des périphériques. Il ne lance jamais `sudo` à votre place.

## Vocabulaire utile

| Terme | Explication courte |
| --- | --- |
| **SMART** | Technologie intégrée aux disques qui rapporte leur état de santé et des compteurs d'erreurs. |
| **smartctl / smartmontools** | Outil Linux qui interroge les données SMART. DiskScope s'appuie dessus. |
| **NVMe** | Protocole des SSD modernes connectés en PCIe (ex. `/dev/nvme0n1`). |
| **Attribut SMART** | Une ligne de compteur, par exemple « Reallocated Sector Count » (ID 5). |
| **VALUE / WORST / THRESH** | Valeur normalisée actuelle, pire valeur historique, seuil constructeur. En SATA, plus c'est haut, mieux c'est. |
| **RAW_VALUE** | Compteur brut, propre au fabricant. C'est souvent lui qui porte l'information réelle. |
| **TUI** | Interface utilisateur dans le terminal (plein écran, clavier). |
| **CLI** | Interface en ligne de commande (options et sortie texte/JSON). |
| **XDG** | Conventions Linux pour placer configuration (`~/.config`) et données (`~/.local/share`). |
| **Durée de vie restante** | Pourcentage d'endurance SSD encore disponible (100 % = neuf). |
| **Usure consommée** | Complément : pourcentage d'endurance déjà utilisé (0 % = neuf). |
| **Percentage Used** | Champ officiel NVMe d'usure estimée, qui peut dépasser 100 %. |

## Fonctionnalités

- Détection automatique des disques via `/sys/class/block`, enrichie par
  `udev` et `smartctl --scan` lorsque disponibles.
- Lecture SMART SATA/ATA, NVMe (via `smartctl`, ou `nvme-cli` en repli) et
  compteurs SCSI/SAS de base.
- Interprétation prudente de l'usure SSD : durée de vie restante, usure
  consommée, `Percentage Used` NVMe et « inconnu » sont distingués. Un
  compteur d'effacements de blocs n'est jamais converti en pourcentage.
- Analyse de santé contextualisée : un attribut isolé produit un
  avertissement, jamais un verdict de disque mort.
- TUI ratatui : tableau de bord, fiche détaillée, attributs SMART, historique
  de température, alertes, recherche, filtres, thèmes, mascotte ASCII,
  rafraîchissement automatique configurable et disposition adaptée aux petits
  terminaux.
- CLI complète avec sortie texte ou JSON valide et codes de retour exploitables.
- Historique SQLite (XDG) : températures, métriques SMART, usure, alertes,
  comparaison de mesures.
- Alertes par seuils et par variation (secteurs réalloués ou instables, erreurs
  NVMe, CRC, température, usure).
- Aucune dépendance à un gestionnaire de paquets ou à une distribution
  particulière à l'exécution.

## Ce que DiskScope ne fait pas

- Il **n'écrit jamais** sur un disque : pas de formatage, de partitionnement,
  de mise à jour de firmware, de réglage SMART (`-s`, `-t`) ou de configuration
  de périphérique.
- Il **ne s'élève jamais** en root tout seul : si SMART nécessite des droits,
  il l'explique et vous décidez (`sudo`, capabilities, groupe, règle udev).
- Il **ne remplace pas** un outil de sauvegarde : un disque « OK » peut
  tomber en panne. Sauvegardez vos données.
- Il ne fonctionne pas sous Windows ou macOS : c'est un outil Linux.
- Il n'affiche pas d'image pixel en fond d'écran : une TUI portable reste du
  texte ; les thèmes apportent des couleurs, un fond coloré et une mascotte
  ASCII (ou votre fichier ASCII).

## Compatibilité

| Distribution | Statut |
| --- | --- |
| Arch Linux et dérivées (CachyOS, Manjaro, EndeavourOS) | Ciblée ; `PKGBUILD` fourni |
| Debian et dérivées (Ubuntu, Linux Mint) | Ciblée ; gabarit Debian fourni |
| Fedora | Ciblée ; compilation depuis les sources |
| openSUSE | Ciblée ; compilation depuis les sources |
| Alpine Linux | Ciblée ; build musl possible |
| Gentoo | Ciblée ; compilation depuis les sources |
| Autres distributions Linux récentes | Interfaces standard Linux uniquement |

DiskScope n'utilise que des interfaces standard : sysfs, `smartctl`,
`nvme-cli`, SQLite et les conventions XDG. Aucune API propre à une
distribution n'est utilisée. Le code est compilé et testé dans l'environnement
de développement fourni ; les paquets Arch/Debian sont des gabarits documentés
qui n'ont pas été construits dans cet environnement. Les tests, eux, ne
dépendent d'aucun matériel.

## Installation

### Prérequis

**Pour exécuter DiskScope :**

- Linux avec `/sys` monté (cas normal) ;
- bibliothèque SQLite (`libsqlite3`, en général déjà présente) ;
- `smartmontools` (recommandé) pour les données SMART SATA/SAS/USB ;
- `nvme-cli` (optionnel) pour NVMe si `smartctl` est absent.

**Pour compiler :**

- Rust 1.80+ (`rustc`, `cargo`) ;
- en-têtes SQLite (`libsqlite3-dev`, `sqlite-devel`, `sqlite-dev`…) **ou**
  l'option Cargo `bundled-sqlite` (nécessite alors un compilateur C) ;
- `pkg-config` et un compilateur C/linker sur la plupart des distributions.

Exemples d'installation des prérequis :

```bash
# Arch / Manjaro / CachyOS
sudo pacman -S rust sqlite smartmontools

# Debian / Ubuntu / Mint
sudo apt install cargo rustc libsqlite3-dev pkg-config build-essential smartmontools

# Fedora
sudo dnf install cargo rust sqlite-devel pkgconf-pkg-config gcc smartmontools

# openSUSE
sudo zypper install cargo rust sqlite3-devel pkg-config gcc smartmontools

# Alpine
sudo apk add cargo rust sqlite-dev pkgconf gcc musl-dev smartmontools

# Gentoo
sudo emerge dev-lang/rust dev-db/sqlite sys-apps/smartmontools
```

### Installation en une commande (toutes distributions)

```bash
git clone https://github.com/AstolfoHC/DiskScope.git && cd DiskScope && ./packaging/quick-install.sh
```

Le script :

1. détecte le gestionnaire de paquets (`pacman`, `apt`, `dnf`, `zypper`,
   `apk`, `emerge`) ;
2. vérifie ce qui manque (Rust, en-têtes SQLite, `pkg-config`, compilateur,
   `smartmontools`) ;
3. **affiche les commandes exactes** et demande confirmation ;
4. compile DiskScope en release ;
5. installe le binaire, la page man et la documentation.

Il n'exécute rien sans l'avoir affiché. Options utiles :

```bash
./packaging/quick-install.sh --dry-run                  # affiche sans exécuter
./packaging/quick-install.sh --yes                      # sans confirmation
./packaging/quick-install.sh --no-deps                  # dépendances déjà présentes
./packaging/quick-install.sh --clean                    # supprime target/ après installation
./packaging/quick-install.sh --remove-source            # supprime le clone après installation
./packaging/quick-install.sh --prefix "$HOME/.local"    # installation sans root
```

### Installation manuelle

```bash
cargo build --release --locked
sudo packaging/install.sh                    # préfixe /usr/local
# ou, sans root :
packaging/install.sh --prefix "$HOME/.local"
```

`install.sh` accepte aussi `--destdir DIR` (staging pour un paquet) et
`--no-build` (installer un binaire déjà compilé).

### Arch Linux (PKGBUILD)

Le fichier `packaging/arch/PKGBUILD` attend une archive source
`diskscope-0.1.0.tar.gz` contenant un répertoire `diskscope-0.1.0/`.

```bash
# depuis le répertoire parent du projet (nommé diskscope)
tar --exclude=target --exclude=.git -czf diskscope-0.1.0.tar.gz diskscope
cd diskscope/packaging/arch
makepkg -si
```

Si votre copie du projet porte un autre nom, adaptez l'archive et son contenu
pour qu'ils correspondent à `$pkgname-$pkgver`.

### Debian / Ubuntu / Mint

```bash
sudo apt install debhelper cargo rustc libsqlite3-dev pkg-config
cp -r packaging/debian .
dpkg-buildpackage -us -uc -b
sudo apt install ../diskscope_0.1.0_amd64.deb
```

Un accès réseau à crates.io (ou un `cargo vendor`) est nécessaire pendant la
compilation. Le gabarit Debian est fourni comme point de départ standard.

### Binaire statique (musl)

Le binaire par défaut est dynamique (glibc + `libsqlite3`). Pour un binaire
autonome :

```bash
rustup target add x86_64-unknown-linux-musl
# un compilateur C et musl-gcc sont nécessaires pour SQLite embarqué
cargo build --release --locked --target x86_64-unknown-linux-musl \
      --features bundled-sqlite
```

Le binaire est alors dans
`target/x86_64-unknown-linux-musl/release/diskscope`. Cette configuration n'a
pas pu être validée dans l'environnement de développement actuel (pas de
chaîne musl ni de compilateur C) ; c'est la configuration Cargo standard
attendue, documentée à titre indicatif.

### Désinstallation

```bash
sudo packaging/uninstall.sh               # binaire + man + doc
sudo packaging/uninstall.sh --purge       # + configuration + historique
```

Avec `--prefix "$HOME/.local"` si vous avez installé sans root.

## Mise à jour

La méthode recommandée est une **réinstallation complète** : récupération des
sources, désinstallation de l'ancienne version (sans toucher aux données),
puis réinstallation.

```bash
cd DiskScope && ./packaging/update.sh
```

Ce que fait `update.sh` :

1. `git pull --ff-only` (refuse de continuer si l'arbre Git a des modifications
   locales) ;
2. désinstalle l'ancienne version avec `uninstall.sh` **sans `--purge`**, donc
   la configuration et l'historique sont conservés ;
3. réinstalle via `quick-install.sh` (dépendances, compilation, installation).

Options : `--prefix DIR`, `--no-deps`, `--no-pull`, `--clean`, `--yes`,
`--dry-run`.

## Nettoyage et désinstallation

### Supprimer les artefacts de compilation

`--clean` exécute `cargo clean` après l'installation : le binaire installé
reste en place, mais `target/` (souvent plusieurs Go) est supprimé.

```bash
./packaging/quick-install.sh --clean   # ou ./packaging/update.sh --clean
```

### Supprimer le répertoire cloné

`--clean` ne supprime **pas** le clone Git. Pour cela, utilisez
`--remove-source` :

```bash
git clone https://github.com/AstolfoHC/DiskScope.git && cd DiskScope
./packaging/quick-install.sh --remove-source
```

Le script refuse de supprimer un répertoire qui ne ressemble pas au projet ou
qui contient des modifications Git non commitées. Après suppression, les
mises à jour nécessiteront un nouveau `git clone`.

Si DiskScope est déjà installé, une suppression manuelle reste possible :

```bash
# vérifiez le chemin et son contenu avant toute suppression
rm -rf /chemin/vers/DiskScope
```

### Supprimer les données utilisateur

```bash
sudo packaging/uninstall.sh --purge   # sudo si installation système
```

Cela supprime le binaire et les fichiers installés, ainsi que :

- `${XDG_CONFIG_HOME:-~/.config}/diskscope`
- `${XDG_DATA_HOME:-~/.local/share}/diskscope` (historique SQLite)

## Démarrage rapide

```bash
diskscope                 # TUI si un terminal est attaché, inventaire sinon
diskscope --list          # liste rapide des disques
diskscope --health        # résumé de santé (peut nécessiter sudo)
sudo diskscope            # TUI avec accès SMART complet
```

Si la lecture SMART est refusée, DiskScope l'indique clairement au lieu
d'inventer des valeurs. Voir [Permissions](#permissions).

## Utilisation de la CLI

```bash
diskscope                      # TUI si terminal, inventaire si sortie redirigée
diskscope --list               # inventaire matériel rapide (sans SMART)
diskscope --device /dev/sda     # fiche d'un disque
diskscope --device /dev/nvme0n1 --smart   # attributs SMART complets
diskscope --all                # tous les disques, SMART complet
diskscope --temperature        # températures
diskscope --health             # synthèse de santé
diskscope --json               # inventaire JSON
diskscope --watch              # rafraîchissement continu
diskscope --watch=10 --health  # toutes les 10 secondes
diskscope --version
```

`--device` accepte un nœud (`/dev/sda`), un nom noyau (`sda`), un modèle ou un
numéro de série. Quand le numéro de série n'est connu que par SMART, DiskScope
interroge les disques en lecture pour établir la correspondance.

### Sous-commandes

```bash
diskscope history                       # disques enregistrés
diskscope history --device /dev/sda      # 20 dernières mesures
diskscope history --device /dev/sda --compare
diskscope alerts                        # alertes enregistrées
diskscope alerts --device /dev/sda
diskscope config --path
diskscope config --show
diskscope config --init
```

### Codes de retour

| Code | Signification |
| --- | --- |
| 0 | Succès, aucun disque en avertissement/critique |
| 1 | Erreur d'usage ou d'exécution (config invalide, disque inconnu, base…) |
| 2 | Au moins un disque en avertissement |
| 3 | Au moins un disque en état critique |

```bash
diskscope --health --json >/dev/null || echo "attention: code $?"
```

## Utilisation de la TUI

`diskscope` sans argument dans un terminal ouvre l'interface.

| Touche | Action |
| --- | --- |
| `↑` `↓` / `k` `j` | Sélectionner un disque |
| `g` / `G` | Premier / dernier disque |
| `Tab` / `←` `→` | Changer d'onglet de détail |
| `1` `2` `3` `4` `5` | Vue d'ensemble / Attributs / Historique / Alertes / Thème |
| `/` | Rechercher (Entrée valide, Échap efface) |
| `f` | Filtre : tous → problèmes → sains |
| `r` | Rafraîchir maintenant |
| `a` | Activer/désactiver le rafraîchissement auto |
| `+` / `-` | Ajuster l'intervalle |
| `PgUp` / `PgDn` | Défiler le panneau de détail |
| `m` | Afficher/masquer la mascotte |
| `t` / `T` | Thème suivant / précédent |
| `b` | Activer/désactiver le fond coloré |
| `y` | Copier un résumé du disque (OSC 52, fonctionne en SSH) |
| `?` / `F1` | Aide |
| `q` / `Ctrl+C` | Quitter |

Couleurs : vert = OK, jaune = avertissement, rouge = critique, gris =
indisponible. Chaque état est aussi écrit en toutes lettres (`OK`, `WARN`,
`CRIT`, `N/A`) : l'interface reste lisible en terminal monochrome. Sur un
terminal étroit ou bas, la liste et le détail s'empilent automatiquement.

### Thèmes et mascotte

- `t` / `T` changent de thème : `default`, `aoi`, `sakura`, `midnight`.
- `b` active/désactive le fond coloré.
- `m` affiche la mascotte ASCII du thème (ou votre fichier ASCII).
- `5` ouvre le panneau « Theme » : thème courant, fond, liste des thèmes,
  raccourcis.

```toml
[ui]
theme = "aoi"
background = true
mascot_file = "/home/moi/mascotte.txt"   # optionnel
```

Les thèmes ne modifient que l'apparence ; les couleurs de santé restent
sémantiques. Une image pixel en fond n'est pas portable dans une TUI :
DiskScope affiche une mascotte ASCII, pas un PNG/JPEG.

## Configuration

Fichier : `~/.config/diskscope/config.toml` (respecte `XDG_CONFIG_HOME`).
Créez-le avec `diskscope config --init`.

```toml
refresh_interval_secs = 5

[thresholds]
temperature_warning_c = 50
temperature_critical_c = 60
reallocated_warning = 1
pending_warning = 1
nvme_media_errors_warning = 1
wear_warning_percent = 80
wear_critical_percent = 95

[history]
enabled = true
retention_days = 180
min_interval_secs = 300

[ui]
color = true
compact = false
hide_unknown = false
history_points = 90
theme = "default"
background = true
# mascot_file = "/home/moi/mascotte.txt"
```

| Clé | Rôle |
| --- | --- |
| `refresh_interval_secs` | Intervalle de rafraîchissement TUI / `--watch`. |
| `thresholds.temperature_*` | Seuils d'avertissement et de criticité (°C). |
| `thresholds.reallocated_warning` | Nombre de secteurs réalloués déclenchant une alerte. |
| `thresholds.pending_warning` | Nombre de secteurs en attente déclenchant une alerte. |
| `thresholds.nvme_media_errors_warning` | Erreurs média NVMe déclenchant une alerte. |
| `thresholds.wear_*` | Seuils d'usure SSD consommée (en %). |
| `history.enabled` | Active l'historique SQLite. |
| `history.retention_days` | Purge des mesures plus anciennes (0 = jamais). |
| `history.min_interval_secs` | Délai minimum entre deux mesures (0 = à chaque rafraîchissement). |
| `ui.color` | Couleurs de la TUI. |
| `ui.compact` | Force la disposition compacte. |
| `ui.hide_unknown` | Masque les disques sans données SMART. |
| `ui.history_points` | Points du graphique de température. |
| `ui.theme` | `default`, `aoi`, `sakura` ou `midnight`. |
| `ui.background` | Fond coloré du thème. |
| `ui.mascot_file` | Fichier ASCII pour la mascotte (`m`). |

Les valeurs manquantes prennent les défauts. Une configuration incohérente
(par exemple seuil d'avertissement ≥ seuil critique) est refusée avec un
message explicite.

## Permissions

La lecture SMART nécessite souvent root, car les nœuds de disque sont
généralement `root:disk` en mode `0660`. DiskScope :

- fonctionne sans root pour tout ce qui est lisible (inventaire sysfs) ;
- détecte les refus de permission et affiche un message explicite ;
- n'appelle **jamais** `sudo` ni aucun mécanisme d'élévation de privilèges.

Options manuelles, selon votre politique de sécurité :

```bash
sudo diskscope --health
# autoriser le binaire (accès bas niveau : à n'accorder qu'en connaissance de cause)
sudo setcap cap_dac_read_search,cap_sys_rawio+ep "$(command -v diskscope)"
# ou accès à tous les disques via le groupe disk
sudo usermod -aG disk "$USER"   # puis se déconnecter/reconnecter
# ou règles udev personnelles pour ajuster les permissions d'un disque
```

Seules des commandes informatives sont lancées : `smartctl -a`,
`smartctl --scan`, `nvme id-ctrl`, `nvme smart-log`, `udevadm info`.

## Comprendre les données SMART

DiskScope conserve les valeurs brutes et ajoute une interprétation prudente.
Le détail complet est dans
[docs/SMART-ATTRIBUTES.md](docs/SMART-ATTRIBUTES.md).

### Absent ≠ zéro

Chaque champ est optionnel. Un attribut que le disque n'expose pas est affiché
`n/a`, jamais `0`. Un `0` affiché signifie que le disque a réellement rapporté
zéro.

### Attributs SATA principaux

| ID | Nom usuel | Interprétation DiskScope |
| --- | --- | --- |
| 5 | Reallocated Sector Count | Avertissement si > 0 ; critique si corrélé à 197/198 |
| 9 | Power-On Hours | Affiché + durée lisible |
| 12 | Power Cycle Count | Affiché |
| 173 | Ave_Block-Erase_Count | **Jamais** converti en pourcentage d'usure |
| 177 | Wear Leveling Count | Affiché brut, non converti en durée de vie |
| 197 | Current Pending Sector | Avertissement si > 0 |
| 198 | Offline Uncorrectable | Avertissement si > 0 |
| 199 | UDMA CRC Error Count | Avertissement orienté câble/connecteur |
| 202 | Percent_Lifetime_Remain | Crucial/Micron uniquement : VALUE = durée de vie restante |
| 231 | SSD Life Left | Samsung uniquement : VALUE = durée de vie restante |
| 233 | Media Wearout Indicator | Intel uniquement : VALUE = indicateur restant |

### Interprétation de l'usure SSD

DiskScope distingue strictement quatre notions :

| Notion | Sens |
| --- | --- |
| `Lifetime Remaining` | Endurance restante (100 % = neuf) |
| `Wear Consumed` | Endurance consommée (0 % = neuf) |
| `Percentage Used` | Champ NVMe officiel d'endurance consommée |
| `Unknown` | Sémantique non vérifiée |

Règles :

- l'ID 173 n'est **jamais** un pourcentage d'usure ;
- l'ID 202 n'est interprété que pour Crucial/Micron ;
- l'ID 231 n'est interprété que pour Samsung ;
- l'ID 233 n'est interprété que pour Intel ;
- pour NVMe, `Percentage Used` est la source officielle et la durée de vie
  restante est explicitement dérivée (100 − utilisé) ;
- si le fabricant ou la sémantique n'est pas documenté, l'affichage est
  `SSD Lifetime Remaining: N/A` et `SSD Wear Consumed: N/A`, sans alerte ;
- aucun pourcentage n'est inventé à partir d'une valeur brute.

Affichage typique :

```
SSD Lifetime Remaining: 98%
SSD Wear Consumed: 2%
Wear Source: Percent_Lifetime_Remain (ID 202)
```

### Règles de santé

Les seuils par défaut sont dans la configuration. Une escalade vers
**critique** exige au moins un élément fort :

- `smart_status.passed = false` (verdict du disque) ;
- `critical_warning` NVMe ≠ 0 ;
- spare NVMe sous le seuil constructeur ;
- au moins deux indicateurs média SATA simultanément non nuls
  (réalloués + en attente + non corrigeables) ;
- attribut SATA marqué en échec par le disque ;
- défauts SCSI cumulés avec erreurs non corrigées.

Ne sont **pas** des pannes à eux seuls : température élevée (problème de
refroidissement), CRC (câble), arrêts brutaux, entrées de journal d'erreurs
anciennes. DiskScope le dit explicitement dans ses messages.

## Historique et alertes

L'historique est stocké dans
`${XDG_DATA_HOME:-~/.local/share}/diskscope/history.db` (SQLite, WAL).

- Une mesure contient les métriques clés et un instantané JSON SMART complet.
- Par défaut, au plus une mesure toutes les 5 minutes
  (`history.min_interval_secs = 300`) pour éviter une base énorme quand la TUI
  rafraîchit toutes les 5 secondes.
- La purge suit `history.retention_days` (180 jours par défaut).
- Le schéma est versionné ; une base v1 est migrée automatiquement en v2
  (ajout de `wear_consumed` et `lifetime_remaining`) sans perdre les mesures.
  Une base créée par une version plus récente est refusée proprement.
- Les alertes sont calculées par comparaison avec la mesure précédente : pas
  de répétition tant que la valeur ne change pas.
- Consultables dans la TUI (onglet Alertes), dans `--watch` et via
  `diskscope alerts`.
- `diskscope history --device /dev/sda --compare` compare les deux dernières
  mesures.

## Sortie JSON

Toutes les commandes acceptent `--json`. Enveloppe stable :

```json
{
  "version": "0.1.0",
  "generated_at": 1790000000,
  "generated_at_human": "2026-12-10 12:00:00",
  "command": "health",
  "devices": [
    {
      "path": "/dev/sda",
      "name": "sda",
      "vendor": "ATA",
      "model": "Samsung SSD 860 EVO 500GB",
      "serial": "S3Z1NB0K123456",
      "capacity_bytes": 500107862016,
      "disk_type": "ssd",
      "interface": "sata",
      "removable": false,
      "rotational": false,
      "smart": { "...": "..." },
      "health": {
        "status": "good",
        "findings": [],
        "wear": {
          "lifetime_remaining": 98,
          "wear_consumed": 2,
          "percentage_used": null,
          "source": "percent_lifetime_remain",
          "confidence": "high"
        }
      },
      "alerts": []
    }
  ]
}
```

- Les valeurs inconnues sont `null`, jamais `0`.
- `command` vaut `list`, `health`, `temperature`, `device`, `all`, ou
  `watch:<mode>`.
- En mode `--watch --json`, un objet JSON compact est émis par ligne
  (NDJSON), pratique pour `jq` ou un collecteur.

## Dépannage

Le guide complet est dans
[docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md). Cas fréquents :

### « Permission denied » / statut N/A

L'accès SMART est restreint. Lancez avec `sudo`, ajoutez votre utilisateur au
groupe `disk` (en connaissance de cause), ou ajustez les permissions via udev.
DiskScope n'élève jamais ses privilèges seul.

### « No SMART tool found »

Installez `smartmontools` (et éventuellement `nvme-cli`). Sans ces outils,
DiskScope reste utilisable en inventaire matériel (`--list`).

### Aucun disque détecté

Vérifiez `/sys/class/block`, `/dev`, les permissions et, en conteneur, que
`/sys` et `/dev` de l'hôte sont bien visibles. DiskScope ignore volontairement
`loop`, `ram`, `zram`, `dm-*`, `md*`, `sr*`, etc., qui ne sont pas des disques
physiques SMART.

### Disque USB non supporté

Le pont USB-SATA/NVMe doit laisser passer les commandes SMART. DiskScope essaie
automatiquement plusieurs types d'accès (`-d sat`…), puis affiche l'erreur
réelle si le pont ne le permet pas.

### La TUI est illisible / couleurs bizarres

Essayez `ui.color = false`, `ui.compact = true`, ou `NO_COLOR=1 diskscope`.
En cas de terminal cassé après un crash : `reset` ou `stty sane`.

### Copie (`y`) sans effet

La copie utilise OSC 52 (presse-papiers du terminal), qui dépend du terminal
et du multiplexeur. Un statut s'affiche en pied d'écran.

### Configuration invalide

```console
$ diskscope --list
diskscope: invalid configuration: temperature_warning_c (90) must be lower than temperature_critical_c (60)
```

Corrigez le fichier, ou repartez des défauts :

```bash
mv ~/.config/diskscope/config.toml ~/.config/diskscope/config.toml.bak
diskscope config --init
```

### Base d'historique corrompue

```bash
mv ~/.local/share/diskscope/history.db ~/history.db.bak
rm -f ~/.local/share/diskscope/history.db-wal ~/.local/share/diskscope/history.db-shm
diskscope history     # recrée une base vide
```

## FAQ

**Pourquoi `sudo` ?**
Parce que `/dev/sda` appartient souvent à `root:disk` et que les commandes
SMART bas niveau sont privilégiées. DiskScope ne l'exécute pas à votre place.

**Pourquoi mon disque est `N/A` ?**
Permissions insuffisantes, `smartctl` absent, pont USB non compatible, disque
virtuel sans SMART, ou disque en veille. Le message affiché donne la cause
quand elle est connue.

**Pourquoi l'usure est `N/A` sur mon SSD ?**
Le fabricant ou l'attribut n'a pas de sémantique documentée dans DiskScope.
C'est volontaire : mieux vaut `N/A` qu'une fausse alerte critique.

**DiskScope écrit-il sur mes disques ?**
Non. Il n'exécute que des commandes informatives de lecture. La seule écriture
est la base d'historique dans votre répertoire XDG.

**Où sont mes données ?**
- Configuration : `~/.config/diskscope/config.toml`
- Historique : `~/.local/share/diskscope/history.db`

**Comment tout désinstaller ?**
`sudo packaging/uninstall.sh --purge`, puis supprimez éventuellement le clone.

**Pourquoi pas d'image de fond ?**
Une TUI portable reste du texte. Les thèmes proposent couleurs, fond coloré et
mascotte ASCII ; une vraie image nécessiterait un protocole graphique propre
au terminal.

**Ça marche sur un serveur sans écran ?**
Oui : la CLI (`--health`, `--json`, `--watch`) est conçue pour ça. La TUI a
besoin d'un terminal.

**Windows / macOS ?**
Non, DiskScope est un outil Linux (sysfs, smartctl Linux, XDG).

## Développement

```bash
cargo build --release --locked
cargo test --locked
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

La suite couvre : parsing SATA/NVMe/SCSI sur fixtures smartctl réalistes,
modèles de disques variés, données absentes (jamais zéro), erreurs de
permissions, commandes manquantes, détection sysfs factice, analyse de santé,
interprétation d'usure, moteur d'alertes, base SQLite et migrations, rendu TUI
(TestBackend), CLI de bout en bout avec faux `smartctl` et faux sysfs,
validité JSON et codes de retour. **Aucun disque physique n'est nécessaire.**

### Architecture

```
src/
  config.rs      configuration XDG, validation
  wear.rs        interprétation centralisée de l'usure SSD
  device/        modèle et détection sysfs/udev/smartctl --scan
  smart/         runner injectable, lecteur, parsers SATA/NVMe/SCSI
  health.rs      analyse contextualisée
  alerts.rs      règles de seuils et de variation
  history.rs     SQLite, migrations, purge, comparaison
  cli/           clap, rendu texte/JSON, codes de retour
  tui/           état, thèmes, mascotte, rendu ratatui
```

Détails : [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

### Packaging

- `packaging/arch/PKGBUILD`
- `packaging/debian/`
- `packaging/install.sh`, `uninstall.sh`, `quick-install.sh`, `update.sh`
- `packaging/diskscope.1` (page man)

## Limites connues

- Les valeurs SMART dépendent des fabricants : DiskScope conserve toujours les
  valeurs brutes et ne prétend pas normaliser chaque champ propriétaire.
- L'usure SSD n'est interprétée que pour des couples fabricant/attribut
  documentés (Crucial/Micron 202, Samsung 231, Intel 233, NVMe
  `Percentage Used`). Les autres modèles affichent `N/A`.
- Le support USB dépend du pont du fabricant.
- Les compteurs SCSI/SAS sont interprétés de façon basique.
- Une image pixel en fond de TUI n'est pas supportée.
- Le binaire statique musl n'est pas produit par défaut et sa configuration n'a
  pas pu être vérifiée dans l'environnement de développement actuel.

## Licence

MIT. Voir [LICENSE](LICENSE).
