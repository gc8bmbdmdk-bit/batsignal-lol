// Faux pote EN LIGNE (serveur relais Supabase) pour tester l'app seul.
//
//   node tools/faux-pote-en-ligne.mjs --code lespotes --name Max --accept   (accepte tes signaux)
//   node tools/faux-pote-en-ligne.mjs --code lespotes --name Léo --refuse   (refuse)
//   node tools/faux-pote-en-ligne.mjs --code lespotes --name Sam --silent   (reçoit, ne répond pas)
//   node tools/faux-pote-en-ligne.mjs --code lespotes --name Lux --signal   (T'ENVOIE un signal)
//
// Le serveur est lu dans src-tauri/relais.json, ou dans les variables
// BATSIGNAL_SUPABASE_URL et BATSIGNAL_SUPABASE_KEY.
// Options : --duree 30 (durée du signal en secondes, pour les tests), --quitter (sort de l'escouade).

import crypto from "node:crypto";
import fs from "node:fs";

const arg = n => process.argv.includes(n);
const val = (n, d) => { const i = process.argv.indexOf(n); return i > 0 ? process.argv[i + 1] : d; };

let url = process.env.BATSIGNAL_SUPABASE_URL, key = process.env.BATSIGNAL_SUPABASE_KEY;
if (!url || !key) {
  try {
    const j = JSON.parse(fs.readFileSync(new URL("../src-tauri/relais.json", import.meta.url)));
    url ||= j.url; key ||= j.cle;
  } catch {}
}
if (!url || !key) { console.error("Serveur inconnu : remplis src-tauri/relais.json"); process.exit(1); }
url = url.replace(/\/+$/, "");

// Même calcul que l'app (src-tauri/src/relais.rs).
const normaliser = c => [...c.toLowerCase()].filter(ch => /[a-z0-9]/.test(ch)).join("");
const code = normaliser(val("--code", ""));
if (code.length < 4) { console.error("Donne le code d'escouade : --code lespotes"); process.exit(1); }
const escouade = crypto.createHash("sha256").update("batsignal:" + code).digest("hex");

const nom = val("--name", "Max");
const h = crypto.createHash("sha1").update("faux-pote:" + nom).digest("hex");
const me = `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20, 32)}`;
const mode = arg("--refuse") ? "refuse" : arg("--silent") ? "silent" : "accept";
const duree = Number(val("--duree", 300));

async function rpc(f, body) {
  const r = await fetch(`${url}/rest/v1/rpc/${f}`, {
    method: "POST",
    headers: { apikey: key, "Content-Type": "application/json" },
    body: JSON.stringify({ p_escouade: escouade, p_membre: me, ...body }),
  });
  const t = await r.text();
  if (!r.ok) throw new Error(`${f} : ${r.status} ${t}`);
  return t ? JSON.parse(t) : null;
}

if (arg("--quitter")) {
  await rpc("bat_quitter", {});
  console.log(`${nom} a quitté l'escouade.`);
  process.exit(0);
}

const topic = `realtime:bat:${escouade}`;
const ws = new WebSocket(`${url.replace(/^http/, "ws")}/realtime/v1/websocket?apikey=${encodeURIComponent(key)}&vsn=1.0.0`);
let ref = 0;
const send = (event, payload, t = topic) => ws.send(JSON.stringify({ topic: t, event, payload, ref: String(++ref), join_ref: "1" }));
setInterval(() => send("heartbeat", {}, "phoenix"), 25000);

ws.onopen = () => send("phx_join", { config: { broadcast: { ack: false, self: false }, presence: { enabled: true, key: me }, private: false } });
ws.onmessage = async ev => {
  const m = JSON.parse(ev.data);
  if (m.event === "phx_reply" && m.ref === "1") {
    if (m.payload.status !== "ok") { console.error("Connexion refusée :", JSON.stringify(m.payload)); process.exit(1); }
    send("presence", { type: "presence", event: "track", payload: { id: me } });
    const etat = await rpc("bat_bonjour", { p_pseudo: nom });
    console.log(`${nom} est dans l'escouade « ${code} » (${mode}). Potes : ${etat.membres.map(x => x.pseudo).join(", ") || "aucun"}`);
    if (arg("--signal")) {
      const r = await rpc("bat_lancer", { p_pseudo: nom, p_duree_s: duree });
      console.log(r.ok ? `→ signal envoyé (${r.sig})` : `→ patience : relance possible dans ${r.reste_s} s`);
      if (!arg("--rester")) setTimeout(() => process.exit(0), 1500);
    }
    return;
  }
  if (m.event !== "broadcast") return;
  const { event, payload: p } = m.payload;
  if (p.id === me || p.de === me) return;
  if (event === "signal") {
    console.log(`← signal de ${p.pseudo}`);
    await rpc("bat_repondre", { p_pseudo: nom, p_sig: p.sig, p_etat: "recu" });
    if (mode !== "silent") {
      setTimeout(async () => {
        await rpc("bat_repondre", { p_pseudo: nom, p_sig: p.sig, p_etat: mode === "accept" ? "accepte" : "refuse" });
        console.log(`→ ${mode === "accept" ? "accepté" : "refusé"}`);
      }, 2500);
    }
  } else if (event === "reponse") {
    console.log(`← ${p.pseudo} : ${p.etat}${p.pour === me ? " (à mon signal)" : ""}`);
  } else if (event === "membre") {
    console.log(`← ${p.pseudo} est dans l'escouade`);
  }
};
ws.onclose = () => { console.log("Connexion fermée."); process.exit(0); };
