# Créer le serveur relais (Supabase, gratuit) : 10 minutes

Le serveur relais permet aux potes de s'envoyer le Bat Signal **par internet**, même s'ils ne sont pas sur le même Wi-Fi. Il ne sert qu'à faire passer les messages (signal, accepté, refusé) : aucune vidéo, aucun fichier.

Offre gratuite de Supabase : largement suffisante pour quelques potes (pas de carte bancaire). Seule règle : un projet sans activité pendant 7 jours est mis en pause. L'app dit « bonjour » au serveur à chaque démarrage du PC, et un petit robot GitHub le réveille chaque jour (`.github/workflows/serveur-reveil.yml`), donc ça ne devrait pas arriver. Si jamais c'est le cas, Supabase envoie un mail et un clic sur « Restore » suffit.

## Étape 1 : créer le compte

1. Va sur **supabase.com** → **Start your project**.
2. Choisis **Continue with GitHub** (le plus simple, ton compte GitHub suffit).

## Étape 2 : créer le projet

1. **New project** (une « organisation » est demandée la première fois : nom au choix, plan **Free**).
2. Nom du projet : `batsignal`.
3. **Database password** : clique sur **Generate a password** et garde-le dans un coin (on n'en aura pas besoin, mais c'est le tien). **Ne le donne à personne, même pas à Claude.**
4. Région : **Europe (Paris)** ou la plus proche de chez vous.
5. **Create new project**, puis attends 1 à 2 minutes que le projet soit prêt.

## Étape 3 : installer le relais (copier-coller)

1. Dans le menu de gauche : **SQL Editor** → **New query**.
2. Colle tout le contenu du fichier [`supabase.sql`](supabase.sql) (dans ce dossier).
3. Clique sur **Run**. Résultat attendu : « Success. No rows returned ».

## Étape 4 : donner l'adresse et la clé publique à Claude

1. Clique sur le bouton **Connect** en haut de la page du projet (ou **Project Settings** → **API Keys**).
2. Copie ces deux valeurs et colle-les à Claude :
   - **Project URL** : ressemble à `https://abcdefghijklmnop.supabase.co`
   - **Publishable key** : commence par `sb_publishable_…` (sur les anciens projets : la clé **anon public**, qui commence par `eyJ…`).

Ces deux valeurs sont **publiques** : elles sont de toute façon intégrées dans l'app que tes potes installent. Le serveur est protégé autrement (les apps n'ont accès qu'aux 4 fonctions du Bat Signal, et chaque escouade est cachée derrière son code).

**À ne jamais donner** : la **Secret key** (`sb_secret_…`) ou **service_role**, et le mot de passe de la base.

## Ensuite (Claude s'en occupe)

- Claude met l'adresse et la clé dans `app/src-tauri/relais.json` et relance la fabrication des installateurs (onglet **Actions** de GitHub).
- Chaque pote installe la nouvelle version, choisit son pseudo et entre **le même code d'escouade** (par exemple `lespotes2026`). Majuscules, espaces et accents ne comptent pas.
- Laisser le code vide = ancien mode réseau local (même Wi-Fi), toujours là pour les tests.

## En cas de souci

- **« serveur injoignable »** dans le panneau : le projet est peut-être en pause (voir plus haut), ou pas d'internet.
- **Potes qui ne reçoivent rien** : vérifie que tout le monde a bien le même code d'escouade (Réglages), et dans Supabase → **Realtime** → **Settings**, que **Allow public access** (accès public aux canaux) est activé (c'est le réglage par défaut).
