-- Bat Signal LoL : serveur relais (Supabase, offre gratuite).
--
-- À coller UNE fois dans Supabase → SQL Editor → Run. Peut être relancé sans
-- risque (tout est en « create or replace » / « if not exists »).
--
-- Principe :
--   * Une « escouade » = un code partagé entre potes. L'app n'envoie jamais le
--     code en clair : seulement son empreinte SHA-256 (64 caractères hexa).
--   * Les apps n'ont AUCUN accès direct aux tables (RLS sans règle) : elles
--     passent uniquement par les fonctions bat_* ci-dessous.
--   * Chaque fonction prévient les apps connectées en temps réel avec
--     realtime.send(), sur le canal public « bat:<empreinte> ».
--   * Anti-spam côté serveur : 5 minutes entre deux signaux d'un même pote.

-- ------------------------------------------------------------------ tables

create table if not exists public.bat_membres (
  escouade text not null,
  id       uuid not null,
  pseudo   text not null,
  vu_le    timestamptz not null default now(),
  primary key (escouade, id)
);

create table if not exists public.bat_signaux (
  id       uuid primary key default gen_random_uuid(),
  escouade text not null,
  de       uuid not null,
  pseudo   text not null,
  cree_le  timestamptz not null default now(),
  duree_s  int not null default 300
);
create index if not exists bat_signaux_escouade on public.bat_signaux (escouade, cree_le desc);

create table if not exists public.bat_reponses (
  signal  uuid not null references public.bat_signaux (id) on delete cascade,
  membre  uuid not null,
  pseudo  text not null,
  etat    text not null check (etat in ('recu', 'accepte', 'refuse')),
  le      timestamptz not null default now(),
  primary key (signal, membre)
);

alter table public.bat_membres  enable row level security;
alter table public.bat_signaux  enable row level security;
alter table public.bat_reponses enable row level security;
-- Aucune règle (policy) : personne ne lit ni n'écrit les tables directement.
revoke all on public.bat_membres, public.bat_signaux, public.bat_reponses from anon, authenticated;

-- ------------------------------------------------------------------ outils

create or replace function public._bat_verifier(p_escouade text, p_pseudo text)
returns text language plpgsql immutable as $$
begin
  if p_escouade !~ '^[0-9a-f]{64}$' then
    raise exception 'escouade invalide';
  end if;
  return left(coalesce(nullif(btrim(p_pseudo), ''), 'Un pote'), 24);
end $$;

create or replace function public._bat_envoyer(p_escouade text, p_event text, p_payload jsonb)
returns void language sql as $$
  select realtime.send(p_payload, p_event, 'bat:' || p_escouade, false);
$$;

-- État complet de l'escouade, vu par un membre.
create or replace function public._bat_etat(p_escouade text, p_membre uuid)
returns jsonb language sql stable as $$
  select jsonb_build_object(
    'membres', coalesce((
      select jsonb_agg(jsonb_build_object('id', m.id, 'pseudo', m.pseudo) order by lower(m.pseudo))
      from public.bat_membres m
      where m.escouade = p_escouade and m.id <> p_membre
    ), '[]'::jsonb),
    -- Dernier signal reçu d'un autre pote, encore valable, sans réponse de ma part.
    'appel', (
      select jsonb_build_object('sig', s.id, 'de', s.de, 'pseudo', s.pseudo,
               'reste_s', ceil(extract(epoch from s.cree_le + make_interval(secs => s.duree_s) - now()))::int)
      from public.bat_signaux s
      where s.escouade = p_escouade and s.de <> p_membre
        and s.cree_le > now() - make_interval(secs => s.duree_s)
        and not exists (select 1 from public.bat_reponses r
                        where r.signal = s.id and r.membre = p_membre and r.etat <> 'recu')
      order by s.cree_le desc limit 1
    ),
    -- Mon dernier signal encore en cours, avec les réponses.
    'mon_signal', (
      select jsonb_build_object('sig', s.id,
               'reste_s', ceil(extract(epoch from s.cree_le + make_interval(secs => s.duree_s) - now()))::int,
               'reponses', coalesce((select jsonb_agg(jsonb_build_object('id', r.membre, 'pseudo', r.pseudo, 'etat', r.etat))
                                     from public.bat_reponses r where r.signal = s.id), '[]'::jsonb))
      from public.bat_signaux s
      where s.escouade = p_escouade and s.de = p_membre
        and s.cree_le > now() - make_interval(secs => s.duree_s)
      order by s.cree_le desc limit 1
    )
  );
$$;

-- ------------------------------------------------------------------ fonctions appelées par l'app

-- Au démarrage de l'app (et quand on change de pseudo) : « je suis là ».
-- Inscrit le pote dans la liste commune et renvoie l'état de l'escouade.
create or replace function public.bat_bonjour(p_escouade text, p_membre uuid, p_pseudo text)
returns jsonb language plpgsql security definer set search_path = public, pg_temp as $$
declare
  v_pseudo text := _bat_verifier(p_escouade, p_pseudo);
  v_avant  text;
begin
  select pseudo into v_avant from bat_membres where escouade = p_escouade and id = p_membre;
  insert into bat_membres (escouade, id, pseudo, vu_le) values (p_escouade, p_membre, v_pseudo, now())
  on conflict (escouade, id) do update set pseudo = excluded.pseudo, vu_le = now();
  if v_avant is distinct from v_pseudo then
    perform _bat_envoyer(p_escouade, 'membre', jsonb_build_object('id', p_membre, 'pseudo', v_pseudo));
  end if;
  -- Ménage : vieux signaux (> 2 jours) et potes absents depuis plus de 90 jours.
  delete from bat_signaux where cree_le < now() - interval '2 days';
  delete from bat_membres where vu_le < now() - interval '90 days';
  return _bat_etat(p_escouade, p_membre);
end $$;

-- Lancer le Bat Signal. Refusé (ok = false) si le précédent date de moins de 5 min.
-- p_duree_s sert aux tests (entre 10 et 300 secondes).
create or replace function public.bat_lancer(p_escouade text, p_membre uuid, p_pseudo text, p_duree_s int default 300)
returns jsonb language plpgsql security definer set search_path = public, pg_temp as $$
declare
  v_pseudo text := _bat_verifier(p_escouade, p_pseudo);
  v_duree  int := least(greatest(coalesce(p_duree_s, 300), 10), 300);
  v_dernier timestamptz;
  v_sig uuid;
begin
  -- Un seul lancement à la fois par pote (deux clics simultanés).
  perform pg_advisory_xact_lock(hashtext(p_escouade || p_membre::text));
  select max(cree_le) into v_dernier from bat_signaux where escouade = p_escouade and de = p_membre;
  if v_dernier is not null and v_dernier > now() - make_interval(secs => v_duree) then
    return jsonb_build_object('ok', false,
      'reste_s', ceil(extract(epoch from v_dernier + make_interval(secs => v_duree) - now()))::int);
  end if;
  insert into bat_membres (escouade, id, pseudo) values (p_escouade, p_membre, v_pseudo)
  on conflict (escouade, id) do update set pseudo = excluded.pseudo, vu_le = now();
  insert into bat_signaux (escouade, de, pseudo, duree_s) values (p_escouade, p_membre, v_pseudo, v_duree)
  returning id into v_sig;
  perform _bat_envoyer(p_escouade, 'signal',
    jsonb_build_object('sig', v_sig, 'de', p_membre, 'pseudo', v_pseudo, 'reste_s', v_duree));
  return jsonb_build_object('ok', true, 'sig', v_sig, 'reste_s', v_duree);
end $$;

-- Répondre à un signal : 'recu' (le portail s'est affiché), 'accepte' ou 'refuse'.
create or replace function public.bat_repondre(p_escouade text, p_membre uuid, p_pseudo text, p_sig uuid, p_etat text)
returns jsonb language plpgsql security definer set search_path = public, pg_temp as $$
declare
  v_pseudo text := _bat_verifier(p_escouade, p_pseudo);
  v_de uuid;
begin
  if p_etat not in ('recu', 'accepte', 'refuse') then
    raise exception 'réponse invalide';
  end if;
  select de into v_de from bat_signaux where id = p_sig and escouade = p_escouade;
  if v_de is null then
    return jsonb_build_object('ok', false);
  end if;
  insert into bat_reponses (signal, membre, pseudo, etat) values (p_sig, p_membre, v_pseudo, p_etat)
  on conflict (signal, membre) do update
    set etat = excluded.etat, pseudo = excluded.pseudo, le = now()
    -- « reçu » n'efface jamais une vraie réponse.
    where bat_reponses.etat = 'recu' or excluded.etat <> 'recu';
  update bat_membres set vu_le = now(), pseudo = v_pseudo where escouade = p_escouade and id = p_membre;
  perform _bat_envoyer(p_escouade, 'reponse',
    jsonb_build_object('sig', p_sig, 'pour', v_de, 'id', p_membre, 'pseudo', v_pseudo, 'etat', p_etat));
  return jsonb_build_object('ok', true);
end $$;

-- Quitter une escouade (changement de code dans les réglages).
create or replace function public.bat_quitter(p_escouade text, p_membre uuid)
returns void language plpgsql security definer set search_path = public, pg_temp as $$
begin
  perform _bat_verifier(p_escouade, '');
  delete from bat_membres where escouade = p_escouade and id = p_membre;
  perform _bat_envoyer(p_escouade, 'depart', jsonb_build_object('id', p_membre));
end $$;

-- Les apps (clé publique « anon ») n'ont le droit d'appeler que ces 4 fonctions.
revoke all on function public._bat_verifier(text, text), public._bat_envoyer(text, text, jsonb),
  public._bat_etat(text, uuid) from public, anon, authenticated;
revoke all on function public.bat_bonjour(text, uuid, text), public.bat_lancer(text, uuid, text, int),
  public.bat_repondre(text, uuid, text, uuid, text), public.bat_quitter(text, uuid) from public;
grant execute on function public.bat_bonjour(text, uuid, text), public.bat_lancer(text, uuid, text, int),
  public.bat_repondre(text, uuid, text, uuid, text), public.bat_quitter(text, uuid) to anon, authenticated;

-- Petit « ping » quotidien (GitHub Actions) : l'offre gratuite met en pause un
-- projet sans activité pendant 7 jours. Ne crée ni ne modifie rien.
create or replace function public.bat_ping()
returns text language sql security definer set search_path = public, pg_temp as $$
  select 'pong (' || (select count(*) from bat_membres) || ' membres)';
$$;
revoke all on function public.bat_ping() from public;
grant execute on function public.bat_ping() to anon, authenticated;
