# Bat Signal LoL : l'app (en ligne ou réseau local)

Petite app Tauri (Windows + Mac) qui dort dans la zone de notification / la barre des menus et sert à appeler les potes sur la Faille.

## Ce que fait la V1

- **Envoi** : double-clic sur le raccourci du bureau (Windows) ou ouverture de l'app (Mac) = signal envoyé à tous les potes du réseau + petite notif « Signal envoyé ». Aussi possible depuis l'icône (« Lancer le signal »).
- **Anti-spam** : impossible de relancer pendant 5 minutes (l'icône devient un anneau vide, et une notif « Patience » s'affiche si on essaie).
- **Réception** : superposition plein écran, léger assombrissement, portail Blitzcrank (vidéos Blender transparentes), boutons « Accepter » / « Refuser » sous Blitzcrank (Entrée / Échap).
  Enchaînement : intro une fois → boucle d'attente de 32 s → fin « accepte », « refuse » ou « timeout » (5 min sans réponse). La réponse attend le prochain point de repos de la boucle (toutes les 4 s, voir `ui/video/portail_e3_reperes.json`) pour enchaîner la fin sans saut ; les fins sont préchargées.
- **Déjà en plein écran** (jeu, film) : juste un petit son. On peut répondre depuis l'icône (« Accepter » / « Refuser »).
- **Acceptation** : tous les autres reçoivent une notif en haut à droite, style fenêtre LoL, avec un message qui varie (« X a rejoint l'escouade », « X débarque sur la Faille »…).
- **Suivi** : un clic sur l'icône ouvre le panneau Hextech : bouton « Lancer le signal » (avec compte à rebours des 5 minutes), réponse de chaque pote (a rejoint, a refusé, a vu le signal, pas de réponse), pseudo, lancement au démarrage, quitter. Le refus n'est visible que par l'expéditeur.
- **Discrète** : lancée au démarrage (option dans le menu de l'icône), aucune fenêtre au repos, pas d'icône dans le Dock, 0 % de processeur au repos (le réseau dort tant que rien n'arrive, aucun minuteur).

## Style Hextech des fenêtres

Inspiré de « Hextech Visual Design // Wild Rift » et « League of Legends Hextech Visual Identity » (Behance) : métal doré (boutons or, équerres), magie bleue réservée à l'action principale, formes carré / losange / cercle.
Couleurs : bleu nuit, filets dorés art déco, losanges, lueur bleu hextech. Tout est dans `ui/` :

- `hextech.css` : couleurs, polices (Cinzel pour les titres, Mulish pour le texte, dans `ui/fonts/`), boutons à angles coupés, séparateurs.
- `smoke.png` : fumée bleue en filaments, générée par `tools/make_smoke.py`.
- `hextech.js` : dessine le cadre doré en SVG autour d'un élément (`HX.frame(el)`).
- `toast.html` : notifications en haut à droite (« X a rejoint l'escouade », « Signal envoyé », « Patience »).
- `panel.html` : panneau de l'icône. Il remplace l'ancien menu natif (qu'on ne peut pas styler) ; il se ferme quand on clique ailleurs.
- `settings.html` : fenêtre de bienvenue / pseudo, sans bordure système.

`ui/overlay.html` (le portail plein écran) joue les vidéos Blender du portail (voir « Réception » plus haut).

## Comment ça marche en ligne (serveur relais)

Les potes entrent tous le même **code d'escouade** dans les réglages (majuscules, espaces et accents ignorés). Le code ne quitte jamais l'ordinateur : l'app n'envoie que son empreinte SHA-256.

- Serveur : un projet **Supabase gratuit**. Mise en place : [`serveur/GUIDE_SUPABASE.md`](../serveur/GUIDE_SUPABASE.md), avec le script [`serveur/supabase.sql`](../serveur/supabase.sql) (tables + 4 fonctions `bat_bonjour`, `bat_lancer`, `bat_repondre`, `bat_quitter`).
- Actions = petits appels HTTPS à ces fonctions. Le serveur vérifie l'anti-spam (5 min), garde la **liste commune** de l'escouade (tous ceux qui ont entré le code), et prévient les autres en temps réel.
- Réception = **une** connexion WebSocket (Supabase Realtime) : au repos l'app dort et ne se réveille que toutes les 25 s pour un battement de cœur. Reconnexion automatique (Wi-Fi coupé, veille).
- Le panneau montre qui est **en ligne** / **hors ligne** (présence Realtime).
- Un PC allumé moins de 5 min après un signal le reçoit quand même au démarrage (rattrapage).
- Adresse + clé publique du serveur : intégrées à la compilation depuis `src-tauri/relais.json` (ou les secrets GitHub `BATSIGNAL_SUPABASE_URL` / `BATSIGNAL_SUPABASE_KEY`). Sans serveur, ou code d'escouade vide : mode réseau local ci-dessous.
- `.github/workflows/serveur-reveil.yml` appelle `bat_ping` chaque jour pour que Supabase ne mette pas le projet en pause.

**Tester en ligne** avec de faux potes (même code que dans l'app) :

```bash
node tools/faux-pote-en-ligne.mjs --code lespotes --name Max --accept
node tools/faux-pote-en-ligne.mjs --code lespotes --name Léo --refuse
node tools/faux-pote-en-ligne.mjs --code lespotes --name Sam --silent
node tools/faux-pote-en-ligne.mjs --code lespotes --name Lux --signal --duree 30
```

Variables de test : `BATSIGNAL_SUPABASE_URL` / `BATSIGNAL_SUPABASE_KEY` (autre serveur, par exemple un Supabase local lancé avec `npx supabase start`), `BATSIGNAL_ESCOUADE=<code>` (version de test), `BATSIGNAL_MODE=local` (forcer le réseau local).

## Comment ça marche (réseau local)

Un seul port UDP, **47474**. Au démarrage, l'app dit « salut » en diffusion sur le réseau ; les autres répondent, et chacun garde la liste des potes vus (avec leur pseudo) dans `config.json`. Le signal et le « X a rejoint » partent en diffusion ; les réponses (reçu, accepté, refusé) partent directement à l'expéditeur.

Fichier de réglages :
- Mac : `~/Library/Application Support/fr.batsignal.lol/config.json`
- Windows : `%APPDATA%\fr.batsignal.lol\config.json`

**En cas de portail qui ne s'affiche pas** : `journal.txt`, dans le même dossier, note chaque étape (appel reçu, plein écran ou non, fenêtre créée, vidéo illisible ou figée). Il reste sur l'ordinateur.

## Développer

```bash
cd app
npm install
tools/preparer_videos.sh         # copie les vidéos du portail dans ui/video (+ HEVC alpha sur Mac)
npx tauri dev                    # version de test
npx tauri build --bundles app    # app Mac (.app)
```

Rust s'installe avec `curl https://sh.rustup.rs -sSf | sh`.

**Tester seul sur un Mac** avec de faux potes (à lancer AVANT l'app) :

```bash
node tools/faux-pote.mjs --name Max --accept    # accepte tes signaux
node tools/faux-pote.mjs --name Léo --refuse    # refuse
node tools/faux-pote.mjs --name Sam --silent    # ne répond pas
node tools/faux-pote.mjs --name Lux --signal    # t'envoie un signal (portail)
node tools/faux-pote.mjs --name Lux --join      # notif « Lux a rejoint »
```

`BATSIGNAL_COOLDOWN_SECS=30` raccourcit les 5 minutes pendant les tests.

## Les installateurs (Windows et Mac)

Construits automatiquement par GitHub Actions (`.github/workflows/build.yml`) à chaque envoi sur GitHub : onglet **Actions** du dépôt → dernier passage → **Artifacts** :
- `BatSignalLoL-Windows` : l'installateur `Bat Signal LoL_x.y.z_x64-setup.exe` et une version portable ;
- `BatSignalLoL-Mac-AppleSilicon` et `BatSignalLoL-Mac-Intel` : un `.dmg` par type de Mac (une app « universelle » contiendrait deux fois les vidéos).

**Vidéos du portail** : elles ne sont pas sur les branches de code mais sur la branche `videos-portail` (WebM pour Windows, `.mov` HEVC alpha pour Mac). La CI n'en prend que le format utile et vérifie qu'elles sont bien dans l'app ; le build échoue sinon. Pour changer une vidéo : refaire `tools/preparer_videos.sh` sur un Mac, puis copier les fichiers sur cette branche avec le même nom.

**Installer chez un pote**
- Windows : l'app n'est pas signée, SmartScreen affiche « Windows a protégé votre ordinateur » → **Informations complémentaires** → **Exécuter quand même**. Laisser cochée « Créer un raccourci sur le bureau » à la fin. Au premier lancement, autoriser Bat Signal dans le pare-feu (réseaux **privés**), et le Wi-Fi doit être en profil « Privé ».
- Mac : glisser l'app dans Applications, puis la première fois clic droit → **Ouvrir** (ou Réglages → Confidentialité et sécurité → **Ouvrir quand même**), car l'app est signée « ad hoc », sans compte développeur Apple. Accepter l'accès au réseau local.
- Le lancement au démarrage s'active tout seul au premier lancement (réglable dans le panneau de l'icône).

## À remplacer plus tard

- Le son de réception (provisoire : « Glass » sur Mac, son de notification système sur Windows, petit carillon synthétisé dans le portail).
- Les icônes (générées par `tools/make_icons.py`, puis `npm run icons`).
