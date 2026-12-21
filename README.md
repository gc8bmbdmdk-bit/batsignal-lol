# Vidéos du portail (séquences e3)

Branche à part, sans code : les vidéos transparentes du portail Blitzcrank.
La CI (`.github/workflows/build.yml`) les copie dans `app/ui/video/` avant de construire les installateurs :
- Windows : `*.webm` (VP9 avec alpha)
- Mac : `*.mov` (HEVC avec alpha, fabriqués par `app/tools/preparer_videos.sh` sur un Mac)

Pour remplacer une vidéo : la mettre ici avec le même nom, puis envoyer la branche.
