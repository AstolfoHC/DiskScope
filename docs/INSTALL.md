# Installation détaillée

DiskScope est un binaire unique. Choisissez la méthode adaptée à votre
distribution ; aucune n'impose Docker, Flatpak ou Snap.

## Installation en une commande

```bash
git clone https://github.com/AstolfoHC/DiskScope.git && cd DiskScope && ./packaging/quick-install.sh
```

`quick-install.sh` détecte le gestionnaire de paquets, montre les commandes
exactes, demande confirmation, compile et installe. Options :

```bash
./packaging/quick-install.sh --dry-run    # simulation complète
./packaging/quick-install.sh --yes        # non interactif
./packaging/quick-install.sh --no-deps    # ne touche pas aux paquets système
./packaging/quick-install.sh --clean      # supprime target/ après installation
./packaging/quick-install.sh --remove-source  # supprime le clone après installation
./packaging/quick-install.sh --prefix "$HOME/.local"
```

## Pré-requis de compilation

| Distribution | Commande |
| --- | --- |
| Arch / Manjaro / CachyOS | `sudo pacman -S rust sqlite` |
| Debian / Ubuntu / Mint | `sudo apt install cargo rustc libsqlite3-dev pkg-config` |
| Fedora | `sudo dnf install cargo rust sqlite-devel` |
| openSUSE | `sudo zypper install cargo rust sqlite3-devel` |
| Alpine | `sudo apk add cargo rust sqlite-dev musl-dev` |
| Gentoo | `sudo emerge dev-lang/rust dev-db/sqlite` |

Rust 1.80+ est requis. Un compilateur C n'est nécessaire que pour l'option
`bundled-sqlite` (binaire statique).

Dépendances d'exécution optionnelles :

- `smartmontools` : données SMART SATA/SAS/USB (recommandé) ;
- `nvme-cli` : repli NVMe si smartmontools est absent.

## Installation manuelle (toutes distributions)

```bash
cargo build --release --locked
sudo packaging/install.sh                    # /usr/local
# ou, sans root :
packaging/install.sh --prefix "$HOME/.local"
```

Options de `install.sh` : `--prefix DIR`, `--destdir DIR` (staging pour
packaging). `CARGO=...` permet de choisir un autre cargo.

Vérifier :

```bash
diskscope --version
diskscope --list
```

## Arch Linux (PKGBUILD)

Le fichier `packaging/arch/PKGBUILD` attend une archive source
`diskscope-0.1.0.tar.gz` contenant un répertoire `diskscope-0.1.0/`.

Depuis le répertoire parent du projet (nommé `diskscope`) :

```bash
tar --exclude=target --exclude=.git -czf diskscope-0.1.0.tar.gz diskscope
cd diskscope/packaging/arch
makepkg -si
```

Si votre copie du projet porte un autre nom, adaptez l'archive et son
contenu pour qu'ils correspondent à `$pkgname-$pkgver`.

`smartmontools` et `nvme-cli` sont des dépendances optionnelles
(`optdepends`) : `makepkg -si` vous les proposera.

## Debian / Ubuntu / Mint

```bash
sudo apt install debhelper cargo rustc libsqlite3-dev pkg-config
cp -r packaging/debian .
dpkg-buildpackage -us -uc -b
sudo apt install ../diskscope_0.1.0_amd64.deb
```

Si les crates Rust ne sont pas disponibles hors ligne, prévoir un accès
réseau à crates.io ou un `cargo vendor` avec la configuration correspondante.
Le gabarit Debian n'a pas été construit dans l'environnement de développement
actuel ; il est fourni comme point de départ standard.

## Fedora / openSUSE / Gentoo / autres

Utiliser l'installation manuelle ci-dessus. Le binaire ne dépend d'aucune
bibliothèque spécifique à une distribution au-delà de glibc et SQLite.

## Alpine Linux et binaire statique musl

Alpine utilise musl. Pour un binaire pleinement statique :

```bash
rustup target add x86_64-unknown-linux-musl
# compilateur C requis pour SQLite embarqué
cargo build --release --locked --target x86_64-unknown-linux-musl \
      --features bundled-sqlite
install -m755 target/x86_64-unknown-linux-musl/release/diskscope ~/.local/bin/
```

Sans `--features bundled-sqlite`, le binaire musl liera dynamiquement
libsqlite3 (présente sur Alpine via `sqlite-libs`).

> Cette configuration statique n'a pas pu être vérifiée dans l'environnement
> de développement actuel (absence de chaîne musl et de compilateur C). La
> commande correspond à la configuration Cargo standard prévue à cet effet.

## Désinstallation

```bash
sudo packaging/uninstall.sh               # binaire + man + doc
sudo packaging/uninstall.sh --purge       # + configuration + historique
```

## Mise à jour (désinstallation + réinstallation)

```bash
cd DiskScope && ./packaging/update.sh
```

`update.sh` exécute `git pull --ff-only`, désinstalle l'ancienne version sans
toucher à la configuration ni à l'historique, puis réinstalle via
`quick-install.sh`. Options : `--prefix DIR`, `--no-deps`, `--no-pull`,
`--clean`, `--yes`, `--dry-run`.

## Nettoyage

```bash
./packaging/quick-install.sh --clean   # ou update.sh --clean
```

Supprime `target/` après l'installation (binaires de compilation).

```bash
./packaging/quick-install.sh --remove-source
```

Supprime carrément le répertoire cloné après installation. Le script refuse un
répertoire qui ne ressemble pas au projet ou qui contient des modifications Git
non commitées. Après suppression, un nouveau clone sera nécessaire pour les
mises à jour. `packaging/uninstall.sh --purge` supprime en plus la
configuration et l'historique.

Sans `--purge`, la configuration et l'historique sont conservés. Les
emplacements sont :

- `${XDG_CONFIG_HOME:-~/.config}/diskscope`
- `${XDG_DATA_HOME:-~/.local/share}/diskscope`

Adaptez `--prefix` si vous avez installé ailleurs (par ex. `$HOME/.local`).

## Vérification après installation

```bash
diskscope --version
diskscope --list
diskscope --health          # nécessite souvent sudo pour SMART
diskscope config --path
man diskscope
```
