// Faux pote pour tester l'app seul, sur une seule machine.
//
//   node tools/faux-pote.mjs --name Max --accept     (répond « accepté » à tes signaux)
//   node tools/faux-pote.mjs --name Léo --refuse     (répond « refusé »)
//   node tools/faux-pote.mjs --name Sam --silent     (reçoit mais ne répond pas)
//   node tools/faux-pote.mjs --name Max --signal     (T'ENVOIE un signal pour voir le portail)
//   node tools/faux-pote.mjs --name Max --join       (simule « Max a rejoint l'escouade »)
//
// Lance le faux pote AVANT l'app (sur une même machine, le dernier
// programme ouvert sur le port reçoit les réponses directes).

import dgram from "node:dgram";
import os from "node:os";
import crypto from "node:crypto";

const PORT = 47474, MAGIC = "BATSIG1";
const arg = n => process.argv.includes(n);
const val = (n, d) => { const i = process.argv.indexOf(n); return i > 0 ? process.argv[i + 1] : d; };
// Identifiant fixe par nom : relancer « Lux » 20 fois donne toujours le même pote, pas 20 Lux.
const nom = val("--name", "Max");
const h = crypto.createHash("sha1").update("faux-pote:" + nom).digest("hex");
const me = { id: `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20, 32)}`, name: nom };
const mode = arg("--refuse") ? "refuse" : arg("--silent") ? "silent" : "accept";

const enc = m => Buffer.concat([Buffer.from(MAGIC), Buffer.from(JSON.stringify(m))]);
const dec = b => { try { return b.subarray(0, 7).toString() === MAGIC ? JSON.parse(b.subarray(7)) : null; } catch { return null; } };
const targets = () => {
  const out = new Set(["255.255.255.255"]);
  for (const list of Object.values(os.networkInterfaces()))
    for (const i of list || []) if (i.family === "IPv4" && !i.internal) {
      const ip = i.address.split(".").map(Number), mask = i.netmask.split(".").map(Number);
      out.add(ip.map((b, k) => (b & mask[k]) | (~mask[k] & 255)).join("."));
    }
  return [...out];
};

const listen = dgram.createSocket({ type: "udp4", reuseAddr: true });
const out = dgram.createSocket("udp4");
const send = (m, addr, port = PORT) => out.send(enc(m), port, addr);
const broadcast = m => targets().forEach(a => send(m, a));
const log = (...a) => console.log(new Date().toLocaleTimeString("fr-FR"), `[${me.name}]`, ...a);

const seen = new Set();
function onMsg(buf, rinfo) {
  const m = dec(buf); if (!m || m.id === me.id) return;
  const key = m.t + m.id + (m.sig || "") + (m.t.startsWith("hello") ? Date.now() >> 10 : "");
  if (seen.has(key)) return; seen.add(key);
  if (m.t === "hello") { send({ t: "hello_back", ...me }, rinfo.address, rinfo.port); log("salut de", m.name); }
  else if (m.t === "hello_back") log("repéré :", m.name);
  else if (m.t === "signal") {
    log(`signal reçu de ${m.name}`);
    send({ t: "received", ...me, sig: m.sig }, rinfo.address, rinfo.port);
    if (mode === "silent") return;
    setTimeout(() => {
      send({ t: "answer", ...me, sig: m.sig, accept: mode === "accept" }, rinfo.address, rinfo.port);
      if (mode === "accept") broadcast({ t: "joined", ...me, sig: m.sig });
      log(mode === "accept" ? "→ accepté" : "→ refusé");
    }, 2500);
  }
  else if (m.t === "received") log(`${m.name} a bien reçu le signal`);
  else if (m.t === "answer") log(`${m.name} a ${m.accept ? "ACCEPTÉ" : "REFUSÉ"}`);
  else if (m.t === "joined") log(`${m.name} a rejoint l'escouade`);
}
listen.on("message", onMsg);
out.on("message", onMsg);
out.bind(0, () => {
  out.setBroadcast(true);
  listen.bind(PORT, () => {
    log(`en ligne (mode ${mode})`);
    broadcast({ t: "hello", ...me });
    if (arg("--signal")) setTimeout(() => { log("j'envoie un signal…"); broadcast({ t: "signal", ...me, sig: crypto.randomUUID() }); }, 1500);
    if (arg("--join")) setTimeout(() => { log("je rejoins l'escouade"); broadcast({ t: "joined", ...me, sig: crypto.randomUUID() }); }, 1500);
    // --signal / --join : action ponctuelle, le faux pote s'en va ensuite (sinon chaque essai
    // laisse un processus qui occupe le port). --reste pour le garder en ligne.
    if ((arg("--signal") || arg("--join")) && !arg("--reste")) setTimeout(() => { log("terminé"); process.exit(0); }, 4000);
  });
});
