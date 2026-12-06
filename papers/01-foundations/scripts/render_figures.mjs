#!/usr/bin/env node
// Pure zero-dependency vector SVG generator for EcoSim Paper 1 (`papers/01-foundations/`).
// Reads live JSON artifacts from `build/` and emits 6 publication-grade, Tufte-clean SVGs
// sized for >= 6.5 pt print legibility on A4 (465 pt printable width).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const paperDir = path.resolve(__dirname, "..");
const repoRoot = path.resolve(paperDir, "../..");
const buildDir = path.join(paperDir, "build");
const figDir = path.join(buildDir, "figures");
fs.mkdirSync(figDir, { recursive: true });

// Remove legacy 9-figure SVG files if present so build/figures stays spotless.
for (const oldFile of [
  "fig2a_puechabon.svg",
  "fig2b_plumber2.svg",
  "fig2c_dois_vizinhos.svg",
  "fig2d_kalimantan.svg",
  "fig3_scoreboard.svg",
  "fig4a_case_a.svg",
  "fig4b_case_b.svg",
  "fig4c_case_c.svg",
]) {
  const p = path.join(figDir, oldFile);
  if (fs.existsSync(p)) fs.unlinkSync(p);
}

const readJson = (name) => JSON.parse(fs.readFileSync(path.join(buildDir, name), "utf8"));
const bio = readJson("bio.json");
const sb = readJson("scoreboard.json");
const cases = readJson("cases.json");

const esc = (s) =>
  String(s)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");

// Format decimal using true Unicode minus (−, U+2212)
const fmtNum = (v, d = 1) => {
  const n = Number(v);
  const s = n.toFixed(d);
  if (s === "-0" || s === `-0.${"0".repeat(d)}`) return s.slice(1);
  return s.startsWith("-") ? `−${s.slice(1)}` : s;
};
const fmtSigned = (v, d = 1) => {
  const n = Number(v);
  const s = fmtNum(n, d);
  return n > 0 && !s.startsWith("−") && s !== "0" && s !== `0.${"0".repeat(d)}` ? `+${s}` : s;
};
const fmtInt = (v) => {
  const n = Math.round(Number(v));
  const s = Math.abs(n).toLocaleString("en-US");
  return n < 0 ? `−${s}` : s;
};

// Unified Okabe–Ito–aligned semantic palette across all 6 figures:
// Charcoal = Observed | Forest Green = Primary EcoSim | Steel Blue = Ablation/Alternative
// Vermilion = Baseline/Risk/Loss | Amber = Secondary/Intermediate/Stated
const PAL = {
  ink: "#1c2420",
  obs: "#2f3a35",
  muted: "#54635b",
  axis: "#6c7b73",
  grid: "#e3e8e5",
  green: "#16653d",
  greenSoft: "#2f855a",
  greenTint: "#eaf4ee",
  blue: "#0072B2",
  blueSoft: "#56B4E9",
  blueTint: "#edf5fb",
  vermilion: "#D55E00",
  vermilionTint: "#fdf1ea",
  amber: "#b87400",
  amberFill: "#E69F00",
  amberTint: "#fcf5e4",
  purple: "#5c4d8a",
  purpleTint: "#f2effa",
  slate: "#75857d",
};

const FONT = "DejaVu Sans, sans-serif";

function svgWrap(w, h, body) {
  return `<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" font-family="${FONT}">
  <style>
    .halo { paint-order: stroke; stroke: #ffffff; stroke-width: 3.4px; stroke-linejoin: round; }
    .halo-sm { paint-order: stroke; stroke: #ffffff; stroke-width: 2.6px; stroke-linejoin: round; }
  </style>
  <rect width="${w}" height="${h}" fill="#ffffff"/>
  ${body}
</svg>
`;
}

function bandPolygon(upperPts, lowerPts, sx, sy) {
  const fwd = upperPts.map(([x, y]) => `${sx(x).toFixed(1)},${sy(y).toFixed(1)}`);
  const rev = [...lowerPts].reverse().map(([x, y]) => `${sx(x).toFixed(1)},${sy(y).toFixed(1)}`);
  return [...fwd, ...rev].join(" ");
}

function openAxes(x, y, w, h) {
  return `
    <line x1="${x}" y1="${y}" x2="${x}" y2="${y + h}" stroke="${PAL.axis}" stroke-width="1.1"/>
    <line x1="${x}" y1="${y + h}" x2="${x + w}" y2="${y + h}" stroke="${PAL.axis}" stroke-width="1.1"/>
  `;
}

// ---------------------------------------------------------------------------
// FIGURE 1: Two-Tier Conserved Architecture & Mid-Run Counterfactual Forking
// ---------------------------------------------------------------------------
function renderFig1Architecture() {
  const W = 900;
  const H = 442;

  let g = `
  <defs>
    <marker id="arr-m" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5.4" markerHeight="5.4" orient="auto-start-reverse">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.muted}"/>
    </marker>
    <marker id="arr-g" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5.6" markerHeight="5.6" orient="auto">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.green}"/>
    </marker>
    <marker id="arr-v" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5.6" markerHeight="5.6" orient="auto">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.vermilion}"/>
    </marker>
    <marker id="arr-p" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5.6" markerHeight="5.6" orient="auto">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.purple}"/>
    </marker>
  </defs>

  <!-- Open Boundary Strip -->
  <rect x="24" y="10" width="852" height="44" rx="5" fill="#f5f8f6" stroke="${PAL.axis}" stroke-width="1.1" stroke-dasharray="5 3"/>
  <text x="450" y="28" text-anchor="middle" font-size="11.6" font-weight="700" fill="${PAL.ink}">OPEN BOUNDARY FLUXES (Explicitly Booked Every Step · Never Silently Dropped)</text>
  <text x="450" y="45" text-anchor="middle" font-size="10.2" fill="${PAL.muted}">Inflows: Solar PAR · Rainfall · Atmospheric CO₂ · Irrigation / Compost / N    |    Outflows: ET · Drainage · Runoff · Respiration · Harvest / Fire CO₂</text>

  <!-- Arrows from Open Boundary into Site Tier & Reserve Tier (22px channel) -->
  <line x1="230" y1="60" x2="230" y2="74" stroke="${PAL.muted}" stroke-width="1.3" marker-start="url(#arr-m)" marker-end="url(#arr-m)"/>
  <line x1="652" y1="60" x2="652" y2="74" stroke="${PAL.muted}" stroke-width="1.3" marker-start="url(#arr-m)" marker-end="url(#arr-m)"/>

  <!-- LEFT CONTAINER: SITE TIER -->
  <rect x="24" y="80" width="444" height="168" rx="7" fill="#ffffff" stroke="${PAL.green}" stroke-width="1.5"/>
  <rect x="24" y="80" width="444" height="26" rx="7" fill="${PAL.greenTint}"/>
  <rect x="24" y="98" width="444" height="8" fill="${PAL.greenTint}"/>
  <text x="36" y="97.5" font-size="11.4" font-weight="700" fill="${PAL.green}">Site Tier (Individual Plants · m²–ha · Hourly–Daily)</text>

  <!-- 4 Coupled Biophysical Domains with generous 26px vertical & 32px horizontal arrow channels -->
  <rect x="36" y="114" width="194" height="48" rx="5" fill="${PAL.blueTint}" stroke="${PAL.blue}" stroke-width="1.1"/>
  <text x="45" y="130" font-size="10.3" font-weight="700" fill="${PAL.blue}">Atmosphere &amp; 3D Optics</text>
  <text x="45" y="144" font-size="9.3" fill="${PAL.ink}">NOAA sun · 3D shadow rays</text>
  <text x="45" y="156" font-size="9.3" fill="${PAL.ink}">Two-leaf &amp; 2D crown PAR</text>

  <rect x="262" y="114" width="194" height="48" rx="5" fill="${PAL.greenTint}" stroke="${PAL.green}" stroke-width="1.1"/>
  <text x="271" y="130" font-size="10.3" font-weight="700" fill="${PAL.green}">Plant Physiology &amp; Growth</text>
  <text x="271" y="144" font-size="9.3" fill="${PAL.ink}">Medlyn VPD · Penman–Monteith ET</text>
  <text x="271" y="156" font-size="9.3" fill="${PAL.ink}">Sapwood pipe model · Allometry</text>

  <rect x="36" y="188" width="194" height="48" rx="5" fill="${PAL.amberTint}" stroke="${PAL.amber}" stroke-width="1.1"/>
  <text x="45" y="204" font-size="10.3" font-weight="700" fill="${PAL.amber}">Layered Soil, Water &amp; SOC</text>
  <text x="45" y="218" font-size="9.3" fill="${PAL.ink}">Wet-canopy film · Runoff · Interflow</text>
  <text x="45" y="230" font-size="9.3" fill="${PAL.ink}">Pedotransfer SOC · N leaching</text>

  <rect x="262" y="188" width="194" height="48" rx="5" fill="${PAL.purpleTint}" stroke="${PAL.purple}" stroke-width="1.1"/>
  <text x="271" y="204" font-size="10.3" font-weight="700" fill="${PAL.purple}">Groundcover, Seeds &amp; Events</text>
  <text x="271" y="218" font-size="9.3" fill="${PAL.ink}">Clonal mulch · Dispersal · Fauna</text>
  <text x="271" y="230" font-size="9.3" fill="${PAL.ink}">Plant · Irrigate · Amend · Build</text>

  <!-- Crisp internal coupling arrows with generous clearance -->
  <line x1="234" y1="138" x2="256" y2="138" stroke="${PAL.muted}" stroke-width="1.3" marker-end="url(#arr-m)"/>
  <line x1="133" y1="168" x2="133" y2="182" stroke="${PAL.muted}" stroke-width="1.3" marker-start="url(#arr-m)" marker-end="url(#arr-m)"/>
  <line x1="359" y1="168" x2="359" y2="182" stroke="${PAL.muted}" stroke-width="1.3" marker-start="url(#arr-m)" marker-end="url(#arr-m)"/>
  <line x1="237" y1="212" x2="255" y2="212" stroke="${PAL.muted}" stroke-width="1.3" marker-start="url(#arr-m)" marker-end="url(#arr-m)"/>

  <!-- Horizontal Bridge Between Tiers -->
  <line x1="474" y1="164" x2="506" y2="164" stroke="${PAL.ink}" stroke-width="1.5" marker-start="url(#arr-m)" marker-end="url(#arr-m)"/>
  <text x="490" y="152" text-anchor="middle" font-size="8.6" font-weight="700" fill="${PAL.muted}">Shared</text>
  <text x="490" y="179" text-anchor="middle" font-size="8.6" font-weight="700" fill="${PAL.muted}">Core</text>

  <!-- RIGHT CONTAINER: RESERVE TIER -->
  <rect x="512" y="80" width="364" height="168" rx="7" fill="#ffffff" stroke="${PAL.vermilion}" stroke-width="1.5"/>
  <rect x="512" y="80" width="364" height="26" rx="7" fill="${PAL.vermilionTint}"/>
  <rect x="512" y="98" width="364" height="8" fill="${PAL.vermilionTint}"/>
  <text x="524" y="97.5" font-size="11.4" font-weight="700" fill="${PAL.vermilion}">Reserve Tier (Tree Cohorts · 100–10,000+ ha · Annual)</text>

  <rect x="524" y="114" width="156" height="122" rx="5" fill="#fdfaf7" stroke="${PAL.vermilion}" stroke-width="1.1"/>
  <text x="533" y="132" font-size="10.2" font-weight="700" fill="${PAL.vermilion}">Stand Cohorts &amp; Fire</text>
  <text x="533" y="151" font-size="9.3" fill="${PAL.ink}">• 3-sublayer canopy layers</text>
  <text x="533" y="169" font-size="9.3" fill="${PAL.ink}">• Regional fertility &amp; CUE</text>
  <text x="533" y="187" font-size="9.3" fill="${PAL.ink}">• Cellular wildfire &amp; wind</text>
  <text x="533" y="205" font-size="9.3" fill="${PAL.ink}">• Necromass &amp; regen banks</text>
  <text x="533" y="224" font-size="9.0" fill="${PAL.muted}">1–25 ha cells · Rayon parallel</text>

  <rect x="708" y="114" width="156" height="122" rx="5" fill="${PAL.purpleTint}" stroke="${PAL.purple}" stroke-width="1.1"/>
  <text x="717" y="132" font-size="10.2" font-weight="700" fill="${PAL.purple}">Silviculture Events</text>
  <text x="717" y="151" font-size="9.3" fill="${PAL.ink}">• Low-fuel buffer corridors</text>
  <text x="717" y="169" font-size="9.3" fill="${PAL.ink}">• Selective block thinning</text>
  <text x="717" y="187" font-size="9.3" fill="${PAL.ink}">• Prescribed burns</text>
  <text x="717" y="205" font-size="9.3" fill="${PAL.ink}">• Enrichment planting</text>
  <text x="717" y="224" font-size="9.0" fill="${PAL.muted}">HWP export vs. on-site NECB</text>

  <!-- Clean 28px arrow channel from Silviculture Events into Stand Cohorts & Fire -->
  <line x1="704" y1="175" x2="686" y2="175" stroke="${PAL.purple}" stroke-width="1.5" marker-end="url(#arr-p)"/>

  <!-- Down arrows into Conservation Ledger -->
  <line x1="246" y1="248" x2="246" y2="266" stroke="${PAL.green}" stroke-width="1.6" marker-end="url(#arr-g)"/>
  <line x1="694" y1="248" x2="694" y2="266" stroke="${PAL.green}" stroke-width="1.6" marker-end="url(#arr-g)"/>

  <!-- CONSERVATION LEDGER BAR -->
  <rect x="24" y="270" width="852" height="46" rx="6" fill="#173828" stroke="#0f261b" stroke-width="1.3"/>
  <text x="450" y="289.5" text-anchor="middle" font-size="11.8" font-weight="700" fill="#eef6ef">DETERMINISTIC SCHEDULER &amp; OPEN-BOUNDARY CONSERVATION LEDGER</text>
  <text x="450" y="307" text-anchor="middle" font-size="10.2" fill="#cfe2d3">Per-Tick Closure (&lt;10⁻⁹ C &amp; H₂O)  ·  Exact 0 mg Elemental N, Stems &amp; Seeds  ·  Opt-in WriteGuard  ·  Same-Target SHA-256 Replay</text>

  <!-- Down arrows into Counterfactual Forking & Provenance -->
  <line x1="246" y1="316" x2="246" y2="332" stroke="${PAL.muted}" stroke-width="1.4" marker-end="url(#arr-m)"/>
  <line x1="694" y1="316" x2="694" y2="332" stroke="${PAL.muted}" stroke-width="1.4" marker-end="url(#arr-m)"/>

  <!-- BOTTOM SIGNATURE PANEL: MID-RUN COUNTERFACTUAL FORKING + EPISTEMIC TAGS -->
  <rect x="24" y="336" width="852" height="96" rx="7" fill="#ffffff" stroke="${PAL.axis}" stroke-width="1.1"/>
  <text x="38" y="354" font-size="10.8" font-weight="700" fill="${PAL.ink}">MID-RUN COUNTERFACTUAL FORKING &amp; EPISTEMIC PROVENANCE</text>

  <!-- Single shared timeline -> fork node -> 2 parallel branches -->
  <line x1="44" y1="392" x2="210" y2="392" stroke="${PAL.ink}" stroke-width="2.4"/>
  <circle cx="44" cy="392" r="4" fill="${PAL.ink}"/>
  <text x="122" y="382" text-anchor="middle" font-size="9.5" fill="${PAL.muted}">Shared spin-up (t₀ → t_fork)</text>
  <text x="122" y="408" text-anchor="middle" font-size="9.0" fill="${PAL.muted}">Identical state, weather &amp; seed</text>

  <!-- Fork Node -->
  <circle cx="216" cy="392" r="7" fill="${PAL.amberFill}" stroke="${PAL.ink}" stroke-width="1.6"/>
  <text x="216" y="419" text-anchor="middle" font-size="9.3" font-weight="700" fill="${PAL.amber}">Fork (t_fork)</text>

  <!-- Upper Branch: Baseline -->
  <path d="M 223 389 C 254 389, 254 371, 286 371 L 538 371" fill="none" stroke="${PAL.vermilion}" stroke-width="2.2" stroke-dasharray="6 3" marker-end="url(#arr-v)"/>
  <text x="292" y="364" font-size="9.6" font-weight="700" fill="${PAL.vermilion}">Baseline Branch (no intervention · SHA-256)</text>

  <!-- Lower Branch: Intervention -->
  <path d="M 223 395 C 254 395, 254 412, 286 412 L 538 412" fill="none" stroke="${PAL.green}" stroke-width="2.4" marker-end="url(#arr-g)"/>
  <text x="292" y="405" font-size="9.6" font-weight="700" fill="${PAL.green}">Intervention Branch (split N · mulch · thinning)</text>

  <!-- Paired Delta Bracket -->
  <path d="M 546 371 L 556 371 L 556 412 L 546 412" fill="none" stroke="${PAL.ink}" stroke-width="1.4"/>
  <line x1="556" y1="391.5" x2="578" y2="391.5" stroke="${PAL.ink}" stroke-width="1.4" marker-end="url(#arr-m)"/>
  <text x="566" y="385" text-anchor="middle" font-size="9.6" font-weight="700" fill="${PAL.ink}">Δ</text>

  <!-- Epistemic Provenance Pills (3 crisp uniform rows) -->
  <rect x="586" y="346" width="278" height="78" rx="5" fill="#f7faf8" stroke="${PAL.grid}" stroke-width="1.0"/>
  <text x="597" y="360" font-size="9.4" font-weight="700" fill="${PAL.ink}">Every Reported Metric Tagged by Provenance:</text>
  <rect x="597" y="366" width="66" height="15" rx="3" fill="${PAL.green}"/><text x="630" y="376.8" text-anchor="middle" font-size="8.7" font-weight="700" fill="#ffffff">Computed</text>
  <text x="670" y="377" font-size="8.9" fill="${PAL.ink}">Physical laws + measured field RMSE</text>
  <rect x="597" y="385" width="66" height="15" rx="3" fill="${PAL.blue}"/><text x="630" y="395.8" text-anchor="middle" font-size="8.7" font-weight="700" fill="#ffffff">Calibrated</text>
  <text x="670" y="396" font-size="8.9" fill="${PAL.ink}">Region-fitted / heuristic ± brackets</text>
  <rect x="597" y="404" width="66" height="15" rx="3" fill="${PAL.amberFill}"/><text x="630" y="414.8" text-anchor="middle" font-size="8.7" font-weight="700" fill="${PAL.ink}">Stated</text>
  <text x="670" y="415" font-size="8.9" fill="${PAL.ink}">Supplied rates / prescriptions</text>
  `;

  fs.writeFileSync(path.join(figDir, "fig1_architecture.svg"), svgWrap(W, H, g));
}

// ---------------------------------------------------------------------------
// FIGURE 2: Global Flux-Tower Transfer (22 PLUMBER2 Sites)
// (a) True 1:1 Square (45°) MODIS vs Coupled EcoSim LAI
// (b) Connected Dry -> Wet Interception Dumbbell/Arrow Plot (Unseen-8 + All-22 LOSO summary)
// ---------------------------------------------------------------------------
function renderFig2Plumber2() {
  const W = 900;
  const H = 412;
  const pl = bio.axis_b_plumber2_22;
  const sites = pl.sites;
  let g = `
  <defs>
    <marker id="arr-wet" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5.2" markerHeight="5.2" orient="auto">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.green}"/>
    </marker>
  </defs>
  `;

  // Panel (a): True 1:1 square (294 x 294 -> exact 45-deg diagonal!)
  const pa = { x: 58, y: 46, w: 294, h: 294 };
  const maxLai = 7.0;
  const sxA = (v) => pa.x + (v / maxLai) * pa.w;
  const syA = (v) => pa.y + pa.h - (v / maxLai) * pa.h;
  const maeDev = pl.summary_development_8.coupled_lai_mae_vs_modis;
  const maeInt = pl.summary_intermediate_6.coupled_lai_mae_vs_modis;
  const maeFin = pl.summary_unseen_final_8.coupled_lai_mae_vs_modis;

  g += `<text x="${pa.x}" y="${pa.y - 20}" font-size="12.2" font-weight="700" fill="${PAL.ink}">(a) Annual-Mean Canopy LAI (22 Towers)</text>`;
  for (let t = 0; t <= 7; t += 1) {
    const gx = sxA(t), gy = syA(t);
    if (t > 0) {
      g += `<line x1="${gx.toFixed(1)}" y1="${pa.y}" x2="${gx.toFixed(1)}" y2="${pa.y + pa.h}" stroke="${PAL.grid}" stroke-width="0.75"/>`;
      g += `<line x1="${pa.x}" y1="${gy.toFixed(1)}" x2="${pa.x + pa.w}" y2="${gy.toFixed(1)}" stroke="${PAL.grid}" stroke-width="0.75"/>`;
    }
    g += `<text x="${gx.toFixed(1)}" y="${pa.y + pa.h + 16}" text-anchor="middle" font-size="10.4" fill="${PAL.muted}">${t}</text>`;
    g += `<text x="${pa.x - 8}" y="${(gy + 3.8).toFixed(1)}" text-anchor="end" font-size="10.4" fill="${PAL.muted}">${t}</text>`;
  }
  g += openAxes(pa.x, pa.y, pa.w, pa.h);
  // True 45° 1:1 diagonal
  g += `<line x1="${sxA(0)}" y1="${syA(0)}" x2="${sxA(maxLai)}" y2="${syA(maxLai)}" stroke="${PAL.slate}" stroke-dasharray="5 3" stroke-width="1.2"/>`;
  g += `<text x="${sxA(6.15).toFixed(1)}" y="${syA(6.48).toFixed(1)}" font-size="9.8" fill="${PAL.slate}" transform="rotate(-45 ${sxA(6.15).toFixed(1)} ${syA(6.48).toFixed(1)})">1:1</text>`;

  const callouts = {
    "GF-Guy": { name: "Paracou", tx: sxA(6.05), ty: syA(6.78), anchor: "middle" },
    "AU-Rob": { name: "Robson Cr.", tx: sxA(6.62), ty: syA(5.60), anchor: "end" },
    "BR-Sa3": { name: "Tapajós", tx: sxA(3.65), ty: syA(5.85), anchor: "end" },
    "AU-Cow": { name: "Cow Bay", tx: sxA(6.88), ty: syA(4.65), anchor: "end" },
    "AU-Ctr": { name: "Cape Trib.", tx: sxA(4.35), ty: syA(6.55), anchor: "end" },
    "FR-Pue": { name: "Puéchabon", tx: sxA(2.55), ty: syA(2.60), anchor: "start" },
  };
  for (const s of sites) {
    const cx = sxA(s.modis_lai);
    const cy = syA(s.coupled_lai);
    if (s.split === "unseen_final_8") {
      g += `<circle cx="${cx.toFixed(1)}" cy="${cy.toFixed(1)}" r="5.0" fill="${PAL.green}" fill-opacity="0.92" stroke="#ffffff" stroke-width="1.0"/>`;
    } else if (s.split === "intermediate_6") {
      const p = `${cx.toFixed(1)},${(cy - 5.2).toFixed(1)} ${(cx - 4.8).toFixed(1)},${(cy + 4.0).toFixed(1)} ${(cx + 4.8).toFixed(1)},${(cy + 4.0).toFixed(1)}`;
      g += `<polygon points="${p}" fill="${PAL.amberFill}" stroke="#ffffff" stroke-width="0.9"/>`;
    } else {
      g += `<rect x="${(cx - 4.2).toFixed(1)}" y="${(cy - 4.2).toFixed(1)}" width="8.4" height="8.4" fill="${PAL.blue}" fill-opacity="0.90" stroke="#ffffff" stroke-width="0.9"/>`;
    }
    if (callouts[s.site]) {
      const c = callouts[s.site];
      g += `<line x1="${cx.toFixed(1)}" y1="${cy.toFixed(1)}" x2="${c.tx.toFixed(1)}" y2="${(c.ty - 3).toFixed(1)}" stroke="${PAL.muted}" stroke-width="0.8"/>`;
      g += `<text class="halo-sm" x="${c.tx.toFixed(1)}" y="${c.ty.toFixed(1)}" text-anchor="${c.anchor}" font-size="9.5" font-weight="700" fill="${PAL.ink}">${esc(c.name)}</text>`;
    }
  }
  g += `<text x="${pa.x + pa.w / 2}" y="${pa.y + pa.h + 36}" text-anchor="middle" font-size="11.0" fill="${PAL.ink}">MODIS Annual-Mean LAI (m² m⁻²)</text>`;
  g += `<text x="18" y="${pa.y + pa.h / 2}" text-anchor="middle" font-size="11.0" fill="${PAL.ink}" transform="rotate(-90 18 ${pa.y + pa.h / 2})">Coupled EcoSim LAI (m² m⁻²)</text>`;

  // Borderless compact legend in empty bottom-right quadrant (MODIS 2.8..6.9, EcoSim 0.1..1.8)
  const lxA = pa.x + pa.w - 196;
  const lyA = pa.y + pa.h - 62;
  g += `<circle cx="${lxA + 8}" cy="${lyA + 8}" r="4.5" fill="${PAL.green}"/><text x="${lxA + 18}" y="${lyA + 11.5}" font-size="9.6" fill="${PAL.ink}">Unseen final (<tspan font-style="italic">n</tspan>=8) · MAE ${fmtNum(maeFin, 2)}</text>`;
  g += `<polygon points="${lxA + 8},${lyA + 22.5} ${lxA + 3.5},${lyA + 31} ${lxA + 12.5},${lyA + 31}" fill="${PAL.amberFill}"/><text x="${lxA + 18}" y="${lyA + 30.5}" font-size="9.6" fill="${PAL.ink}">Intermediate (<tspan font-style="italic">n</tspan>=6) · MAE ${fmtNum(maeInt, 2)}</text>`;
  g += `<rect x="${lxA + 4}" y="${lyA + 42}" width="8" height="8" fill="${PAL.blue}"/><text x="${lxA + 18}" y="${lyA + 49.5}" font-size="9.6" fill="${PAL.ink}">In-sample (<tspan font-style="italic">n</tspan>=8) · MAE ${fmtNum(maeDev, 2)}</text>`;

  // Panel (b): Connected Dry -> Wet Interception Dumbbell/Arrow Plot (8 Unseen Final Towers + All-22 Summary)
  const pb = { x: 518, y: 46, w: 358, h: 294 };
  const humanTowerNames = {
    "US-SRG": "Santa Rita (US · GRA)",
    "AU-GWW": "Great W. Wdl. (AU · SAV)",
    "IT-Noe": "Arca di Noè (IT · CSH)",
    "AU-TTE": "Ti Tree East (AU · OSH)",
    "AU-Gin": "Gingin (AU · WSA)",
    "AU-Ctr": "Cape Trib. (AU · EBF)",
    "US-Var": "Vaira Ranch (US · GRA)",
    "AU-Cow": "Cow Bay (AU · EBF)",
  };
  const unseenSites = sites
    .filter((s) => s.split === "unseen_final_8")
    .sort((a, b) => a.coupled_wet_et_rmse - b.coupled_wet_et_rmse);
  const maxEt = 2.05;
  const sxB = (v) => pb.x + (v / maxEt) * pb.w;

  g += `<text x="${pb.x}" y="${pb.y - 20}" font-size="12.2" font-weight="700" fill="${PAL.ink}">(b) Dry → Wet ET RMSE Jump (8 Unseen Towers)</text>`;
  for (const t of [0.0, 0.5, 1.0, 1.5, 2.0]) {
    const gx = sxB(t);
    if (t > 0) {
      g += `<line x1="${gx.toFixed(1)}" y1="${pb.y}" x2="${gx.toFixed(1)}" y2="${pb.y + pb.h}" stroke="${PAL.grid}" stroke-width="0.75"/>`;
    }
    g += `<text x="${gx.toFixed(1)}" y="${pb.y + pb.h + 16}" text-anchor="middle" font-size="10.4" fill="${PAL.muted}">${fmtNum(t, 1)}</text>`;
  }
  g += openAxes(pb.x, pb.y, pb.w, pb.h);

  // Vertical dashed mean lines across the 8 unseen rows only (y = pb.y .. sepY), using LOSO consistently with Table 3
  const sepY = pb.y + 246;
  const sFin = pl.summary_unseen_final_8.mean_et_rmse_mm_day;
  const xWetM = sxB(sFin.coupled_wet);
  const xKmM = sxB(sFin.plumber_3km27_loso);
  const xLinM = sxB(sFin.plumber_1lin_loso);

  g += `<line x1="${xWetM.toFixed(1)}" y1="${pb.y}" x2="${xWetM.toFixed(1)}" y2="${sepY}" stroke="${PAL.green}" stroke-dasharray="4 3" stroke-width="1.3"/>`;
  g += `<line x1="${xKmM.toFixed(1)}" y1="${pb.y}" x2="${xKmM.toFixed(1)}" y2="${sepY}" stroke="${PAL.vermilion}" stroke-dasharray="4 3" stroke-width="1.3"/>`;
  g += `<line x1="${xLinM.toFixed(1)}" y1="${pb.y}" x2="${xLinM.toFixed(1)}" y2="${sepY}" stroke="${PAL.slate}" stroke-dasharray="2 3" stroke-width="1.1"/>`;
  g += `<text x="${(xWetM - 3).toFixed(1)}" y="${pb.y - 4}" text-anchor="end" font-size="8.8" font-weight="700" fill="${PAL.green}">Wet mean ${fmtNum(sFin.coupled_wet, 2)}</text>`;
  g += `<text x="${xKmM.toFixed(1)}" y="${pb.y - 4}" text-anchor="middle" font-size="8.8" font-weight="700" fill="${PAL.vermilion}">3km27 ${fmtNum(sFin.plumber_3km27_loso, 2)}</text>`;
  g += `<text x="${(xLinM + 3).toFixed(1)}" y="${pb.y - 4}" text-anchor="start" font-size="8.8" font-weight="700" fill="${PAL.slate}">1lin ${fmtNum(sFin.plumber_1lin_loso, 2)}</text>`;

  const drawDumbbellRow = (cy, label, dryVal, wetVal, blindVal, kmVal, boldLabel = false) => {
    const xDry = sxB(dryVal);
    const xWet = sxB(wetVal);
    const xBlind = sxB(blindVal);
    const xKm = sxB(kmVal);
    g += `<line x1="${pb.x}" y1="${cy.toFixed(1)}" x2="${pb.x + pb.w}" y2="${cy.toFixed(1)}" stroke="#f0f3f1" stroke-width="1.0"/>`;
    g += `<text x="${pb.x - 8}" y="${(cy + 3.5).toFixed(1)}" text-anchor="end" font-size="9.8" font-weight="${boldLabel ? "700" : "600"}" fill="${boldLabel ? PAL.ink : PAL.obs}">${esc(label)}</text>`;
    // Dry -> Wet arrow (when delta >= 0.04 mm/d show arrowhead, else short connector)
    if (xDry - xWet > 9) {
      g += `<line x1="${(xDry - 4.2).toFixed(1)}" y1="${cy.toFixed(1)}" x2="${(xWet + 7.2).toFixed(1)}" y2="${cy.toFixed(1)}" stroke="${PAL.green}" stroke-width="2.1" marker-end="url(#arr-wet)"/>`;
    } else if (Math.abs(xDry - xWet) > 1.5) {
      g += `<line x1="${xDry.toFixed(1)}" y1="${cy.toFixed(1)}" x2="${xWet.toFixed(1)}" y2="${cy.toFixed(1)}" stroke="${PAL.green}" stroke-width="2.0"/>`;
    }
    // PLUMBER1-style 3km27 (LOSO) open vermilion square (matches vertical vermilion dashed line!)
    g += `<rect x="${(xKm - 4.2).toFixed(1)}" y="${(cy - 4.2).toFixed(1)}" width="8.4" height="8.4" fill="#ffffff" stroke="${PAL.vermilion}" stroke-width="1.9"/>`;
    // Blind prior + wet steel-blue diamond
    const dm = `${xBlind.toFixed(1)},${(cy - 4.8).toFixed(1)} ${(xBlind + 4.8).toFixed(1)},${cy.toFixed(1)} ${xBlind.toFixed(1)},${(cy + 4.8).toFixed(1)} ${(xBlind - 4.8).toFixed(1)},${cy.toFixed(1)}`;
    g += `<polygon points="${dm}" fill="${PAL.blue}" stroke="#ffffff" stroke-width="0.9"/>`;
    // Dry coupled open green circle
    g += `<circle cx="${xDry.toFixed(1)}" cy="${cy.toFixed(1)}" r="4.2" fill="#ffffff" stroke="${PAL.green}" stroke-width="1.7"/>`;
    // Wet coupled solid green circle
    g += `<circle cx="${xWet.toFixed(1)}" cy="${cy.toFixed(1)}" r="4.8" fill="${PAL.green}" stroke="#ffffff" stroke-width="0.9"/>`;
  };

  unseenSites.forEach((s, i) => {
    const cy = pb.y + 18 + i * 29.5;
    drawDumbbellRow(
      cy,
      humanTowerNames[s.site] || s.site,
      s.coupled_et_rmse,
      s.coupled_wet_et_rmse,
      s.coupled_unanchored_wet_et_rmse,
      s.plumber_3km27_loso_et_rmse,
    );
  });

  // Separator + All-22 LOSO summary row at bottom of panel (b)
  const sAll = pl.summary_all_22.mean_et_rmse_mm_day;
  g += `<line x1="${pb.x - 135}" y1="${sepY}" x2="${pb.x + pb.w}" y2="${sepY}" stroke="${PAL.axis}" stroke-width="0.9" stroke-dasharray="3 2"/>`;
  drawDumbbellRow(
    sepY + 24,
    "All 22 towers (LOSO)",
    sAll.coupled,
    sAll.coupled_wet,
    sAll.coupled_unanchored_wet,
    sAll.plumber_3km27_loso,
    true,
  );

  g += `<text x="${pb.x + pb.w / 2}" y="${pb.y + pb.h + 36}" text-anchor="middle" font-size="11.0" fill="${PAL.ink}">Daily ET RMSE (mm d⁻¹; lower is better)</text>`;

  // Clean bottom horizontal symbol legend across full figure width
  const lyB = 398;
  g += `<circle cx="332" cy="${lyB - 3.5}" r="4.0" fill="#ffffff" stroke="${PAL.green}" stroke-width="1.7"/>`;
  g += `<line x1="337" y1="${lyB - 3.5}" x2="352" y2="${lyB - 3.5}" stroke="${PAL.green}" stroke-width="1.9" marker-end="url(#arr-wet)"/>`;
  g += `<circle cx="358" cy="${lyB - 3.5}" r="4.5" fill="${PAL.green}"/>`;
  g += `<text x="367" y="${lyB}" font-size="9.6" fill="${PAL.ink}">Coupled Dry → Wet</text>`;

  g += `<polygon points="502,${lyB - 8} 506.5,${lyB - 3.5} 502,${lyB + 1} 497.5,${lyB - 3.5}" fill="${PAL.blue}"/>`;
  g += `<text x="511" y="${lyB}" font-size="9.6" fill="${PAL.ink}">Blind biome prior + wet</text>`;

  g += `<rect x="652" y="${lyB - 7.5}" width="8" height="8" fill="#ffffff" stroke="${PAL.vermilion}" stroke-width="1.9"/>`;
  g += `<text x="665" y="${lyB}" font-size="9.6" fill="${PAL.ink}">PLUMBER1-style 3km27 (LOSO)</text>`;

  fs.writeFileSync(path.join(figDir, "fig2_plumber2.svg"), svgWrap(W, H, g));
}

// ---------------------------------------------------------------------------
// FIGURE 3: 3-Panel Multi-Biome Site Stress-Test Composite
// (a) Puéchabon Oak Drought (Control -> Dry 4-yr slope/dumbbell + Spring/Summer GPP bias)
// (b) Dois Vizinhos 42-Month Restoration Trajectory
// (c) Central Kalimantan Shorea (N = 368 Obs vs Pred scatter + Exposed - Shaded 95% CI strip)
// ---------------------------------------------------------------------------
function renderFig3SiteDiagnostics() {
  const W = 900;
  const H = 374;
  let g = `
  <defs>
    <marker id="arr-pue" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5" markerHeight="5" orient="auto">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.muted}"/>
    </marker>
    <marker id="arr-dv" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5.5" markerHeight="5.5" orient="auto">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.vermilion}"/>
    </marker>
  </defs>
  `;

  // ===== PANEL (a): Puéchabon Oak Drought (Paired Control -> Dry Transpiration + Seasonal GPP Bias) =====
  const sup = bio.axis_a_puechabon.supplied_oak_lai;
  const cpl = bio.axis_a_puechabon.coupled_two_leaf;
  const shed = bio.axis_a_puechabon.coupled_two_leaf_shedding;
  const meanOf = (arr) => arr.reduce((a, b) => a + b, 0) / arr.length;

  const pa = { x: 50, y: 36, w: 234, h: 196 };
  const yMinA = 210, yMaxA = 475;
  const syA = (v) => pa.y + pa.h - ((v - yMinA) / (yMaxA - yMinA)) * pa.h;
  g += `<text x="${pa.x - 4}" y="${pa.y - 14}" font-size="11.4" font-weight="700" fill="${PAL.ink}">(a) Puéchabon Oak Drought</text>`;
  for (const t of [250, 300, 350, 400, 450]) {
    const gy = syA(t);
    g += `<line x1="${pa.x}" y1="${gy.toFixed(1)}" x2="${pa.x + pa.w}" y2="${gy.toFixed(1)}" stroke="${PAL.grid}" stroke-width="0.75"/>`;
    g += `<text x="${pa.x - 6}" y="${(gy + 3.5).toFixed(1)}" text-anchor="end" font-size="9.6" fill="${PAL.muted}">${t}</text>`;
  }
  g += openAxes(pa.x, pa.y, pa.w, pa.h);
  g += `<text x="14" y="${pa.y + pa.h / 2}" text-anchor="middle" font-size="10.0" fill="${PAL.ink}" transform="rotate(-90 14 ${pa.y + pa.h / 2})">Annual Transpiration (mm yr⁻¹)</text>`;

  const obsLaiDrop = Math.round(((sup.mean_lai.control - sup.mean_lai.dry) / sup.mean_lai.control) * 100);
  const shedLaiDrop = Math.round(((shed.mean_lai.control - shed.mean_lai.dry) / shed.mean_lai.control) * 100);
  const cplLaiDrop = Math.round(((cpl.mean_lai.control - cpl.mean_lai.dry) / cpl.mean_lai.control) * 100);
  const pueArms = [
    { lbl: "Obs.", sub: `−${obsLaiDrop}% LAI`, c: sup.annual_transpiration_mm.obs_control, d: sup.annual_transpiration_mm.obs_dry, col: PAL.obs },
    { lbl: "Supplied", sub: "obs LAI", c: sup.annual_transpiration_mm.sim_control, d: sup.annual_transpiration_mm.sim_dry, col: PAL.blue },
    { lbl: "+Shed", sub: `−${shedLaiDrop}% LAI`, c: shed.annual_transpiration_mm.sim_control, d: shed.annual_transpiration_mm.sim_dry, col: PAL.green },
    { lbl: "Coupled", sub: `−${cplLaiDrop}% LAI`, c: cpl.annual_transpiration_mm.sim_control, d: cpl.annual_transpiration_mm.sim_dry, col: PAL.amber },
  ];
  pueArms.forEach((a, i) => {
    const cx = pa.x + 30 + i * 58;
    const mc = meanOf(a.c);
    const md = meanOf(a.d);
    // Faint 4-year individual dots (2004-2007) slightly offset left (control) and right (dry)
    for (let yr = 0; yr < 4; yr++) {
      g += `<circle cx="${(cx - 8).toFixed(1)}" cy="${syA(a.c[yr]).toFixed(1)}" r="2.2" fill="${a.col}" fill-opacity="0.34"/>`;
      g += `<circle cx="${(cx + 8).toFixed(1)}" cy="${syA(a.d[yr]).toFixed(1)}" r="2.2" fill="#ffffff" stroke="${a.col}" stroke-opacity="0.55" stroke-width="1.1"/>`;
    }
    // Mean Control -> Dry arrow
    g += `<line x1="${cx}" y1="${(syA(mc) + 4.5).toFixed(1)}" x2="${cx}" y2="${(syA(md) - 7.5).toFixed(1)}" stroke="${a.col}" stroke-width="2.0" marker-end="url(#arr-pue)"/>`;
    g += `<circle cx="${cx}" cy="${syA(mc).toFixed(1)}" r="4.6" fill="${a.col}" stroke="#ffffff" stroke-width="0.9"/>`;
    g += `<circle cx="${cx}" cy="${syA(md).toFixed(1)}" r="4.5" fill="#ffffff" stroke="${a.col}" stroke-width="2.0"/>`;
    // Drop annotation below dry mean dot
    g += `<text class="halo-sm" x="${cx}" y="${(syA(md) + 15.5).toFixed(1)}" text-anchor="middle" font-size="8.6" font-weight="700" fill="${a.col}">−${Math.round(mc - md)}</text>`;
    g += `<text x="${cx}" y="${pa.y + pa.h + 14}" text-anchor="middle" font-size="9.4" font-weight="700" fill="${PAL.ink}">${esc(a.lbl)}</text>`;
    g += `<text x="${cx}" y="${pa.y + pa.h + 25}" text-anchor="middle" font-size="8.3" fill="${PAL.muted}">${esc(a.sub)}</text>`;
  });
  // Tiny inline dot key at top-left of panel (a)
  g += `<circle cx="${pa.x + 8}" cy="${pa.y + 8}" r="3.4" fill="${PAL.obs}"/><text x="${pa.x + 15}" y="${pa.y + 11.2}" font-size="8.4" fill="${PAL.muted}">Control</text>`;
  g += `<circle cx="${pa.x + 62}" cy="${pa.y + 8}" r="3.4" fill="#ffffff" stroke="${PAL.obs}" stroke-width="1.6"/><text x="${pa.x + 69}" y="${pa.y + 11.2}" font-size="8.4" fill="${PAL.muted}">Dry (faint: 2004–07)</text>`;

  // Sub-strip (a2): Seasonal GPP Bias (exposes Spring +2.68 vs Summer -0.97 cancellation!)
  const pa2 = { x: 50, y: 292, w: 234, h: 48 };
  const sxGpp = (v) => pa2.x + ((v - (-1.75)) / (3.85 - (-1.75))) * pa2.w;
  const zeroGpp = sxGpp(0);
  const sprB = cpl.gpp.spring_apr_jun_dt_bias_g_c_m2_day;
  const sumB = cpl.gpp.summer_jul_aug_dt_bias_g_c_m2_day;
  g += `<text x="${pa2.x - 4}" y="${pa2.y - 8}" font-size="9.5" font-weight="700" fill="${PAL.ink}">Coupled GPP Seasonal Bias (g C m⁻² d⁻¹)</text>`;
  g += `<line x1="${zeroGpp.toFixed(1)}" y1="${pa2.y}" x2="${zeroGpp.toFixed(1)}" y2="${pa2.y + pa2.h}" stroke="${PAL.ink}" stroke-width="1.0"/>`;
  // Spring bar
  g += `<rect x="${zeroGpp.toFixed(1)}" y="${pa2.y + 5}" width="${(sxGpp(sprB) - zeroGpp).toFixed(1)}" height="14" rx="2" fill="${PAL.green}" fill-opacity="0.85"/>`;
  g += `<text x="${(zeroGpp - 5).toFixed(1)}" y="${pa2.y + 15.5}" text-anchor="end" font-size="8.8" fill="${PAL.ink}">Apr–Jun</text>`;
  g += `<text x="${(sxGpp(sprB) + 4).toFixed(1)}" y="${pa2.y + 15.5}" font-size="8.8" font-weight="700" fill="${PAL.green}">+${fmtNum(sprB, 2)}</text>`;
  // Summer bar
  g += `<rect x="${sxGpp(sumB).toFixed(1)}" y="${pa2.y + 26}" width="${(zeroGpp - sxGpp(sumB)).toFixed(1)}" height="14" rx="2" fill="${PAL.vermilion}" fill-opacity="0.85"/>`;
  g += `<text x="${(zeroGpp + 5).toFixed(1)}" y="${pa2.y + 36.5}" font-size="8.8" fill="${PAL.ink}">Jul–Aug</text>`;
  g += `<text x="${(sxGpp(sumB) - 4).toFixed(1)}" y="${pa2.y + 36.5}" text-anchor="end" font-size="8.8" font-weight="700" fill="${PAL.vermilion}">${fmtNum(sumB, 2)}</text>`;
  g += `<text x="${pa2.x + pa2.w / 2}" y="${pa2.y + pa2.h + 17}" text-anchor="middle" font-size="8.5" fill="${PAL.muted}">Annual GPP +24% · <tspan font-style="italic">R</tspan><tspan dy="2" font-size="6.8">a</tspan><tspan dy="-2"> 759 &lt; </tspan><tspan font-style="italic">R</tspan><tspan dy="2" font-size="6.8">eco</tspan><tspan dy="-2"> 1,023 g C m⁻² yr⁻¹</tspan></text>`;

  // ===== PANEL (b): Dois Vizinhos 42-Month Restoration Trajectory =====
  const heightCsv = fs
    .readFileSync(path.join(repoRoot, "data/sites/dois-vizinhos/height.csv"), "utf8")
    .trim()
    .split(/\r?\n/)
    .slice(1)
    .map((line) => {
      const [m, h] = line.split(",").map(Number);
      return { month: m, height: h };
    });
  const defArm = bio.axis_c_dois_vizinhos.arms.default;
  const pioArm = bio.axis_c_dois_vizinhos.arms.pioneer_wood;
  const pb = { x: 342, y: 36, w: 230, h: 256 };
  const sxB = (m) => pb.x + (m / 46) * pb.w;
  const syB = (h) => pb.y + pb.h - (h / 7.2) * pb.h;
  const polyB = (pts) => pts.map(([x, y]) => `${sxB(x).toFixed(1)},${syB(y).toFixed(1)}`).join(" ");
  const defPts = [[0, 0.4], ...defArm.heights_6m_steps.map((p) => [p.month, p.height_m])];
  const pioPts = [[0, 0.4], ...pioArm.heights_6m_steps.map((p) => [p.month, p.height_m])];

  g += `<text x="${pb.x - 4}" y="${pb.y - 14}" font-size="11.4" font-weight="700" fill="${PAL.ink}">(b) Dois Vizinhos (<tspan font-style="italic">Trema</tspan>, 42 mo)</text>`;
  for (let m = 0; m <= 42; m += 6) {
    const gx = sxB(m);
    if (m > 0) g += `<line x1="${gx.toFixed(1)}" y1="${pb.y}" x2="${gx.toFixed(1)}" y2="${pb.y + pb.h}" stroke="${PAL.grid}" stroke-width="0.75"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pb.y + pb.h + 15}" text-anchor="middle" font-size="9.6" fill="${PAL.muted}">${m}</text>`;
  }
  for (let h = 0; h <= 7; h += 1) {
    const gy = syB(h);
    if (h > 0) g += `<line x1="${pb.x}" y1="${gy.toFixed(1)}" x2="${pb.x + pb.w}" y2="${gy.toFixed(1)}" stroke="${PAL.grid}" stroke-width="0.75"/>`;
    g += `<text x="${pb.x - 6}" y="${(gy + 3.5).toFixed(1)}" text-anchor="end" font-size="9.6" fill="${PAL.muted}">${h}</text>`;
  }
  g += openAxes(pb.x, pb.y, pb.w, pb.h);
  g += `<polyline fill="none" stroke="${PAL.blue}" stroke-width="1.9" stroke-dasharray="5 3" points="${polyB(pioPts)}"/>`;
  g += `<polyline fill="none" stroke="${PAL.green}" stroke-width="2.3" points="${polyB(defPts)}"/>`;
  g += `<polyline fill="none" stroke="${PAL.obs}" stroke-width="1.8" stroke-opacity="0.85" points="${polyB(heightCsv.map((p) => [p.month, p.height]))}"/>`;
  for (const p of heightCsv) {
    g += `<circle cx="${sxB(p.month).toFixed(1)}" cy="${syB(p.height).toFixed(1)}" r="3.8" fill="${PAL.obs}" stroke="#ffffff" stroke-width="0.9"/>`;
  }
  // Direct end-of-line labels (no legend box, zero curve overlap!)
  g += `<text class="halo-sm" x="${(sxB(41) - 4).toFixed(1)}" y="${(syB(pioArm.closing_height_m) - 8).toFixed(1)}" text-anchor="end" font-size="8.8" font-weight="700" fill="${PAL.blue}">Pioneer ${fmtNum(pioArm.closing_height_m, 2)} m</text>`;
  g += `<text class="halo-sm" x="${(sxB(42) + 4).toFixed(1)}" y="${(syB(5.95) + 1).toFixed(1)}" font-size="8.8" font-weight="700" fill="${PAL.obs}">Obs</text>`;
  g += `<text class="halo-sm" x="${(sxB(42) + 4).toFixed(1)}" y="${(syB(5.95) + 11).toFixed(1)}" font-size="8.4" fill="${PAL.obs}">5.95</text>`;
  g += `<line x1="${sxB(37).toFixed(1)}" y1="${syB(5.72).toFixed(1)}" x2="${sxB(38.2).toFixed(1)}" y2="${syB(4.62).toFixed(1)}" stroke="${PAL.green}" stroke-width="0.9"/>`;
  g += `<text class="halo-sm" x="${sxB(38.5).toFixed(1)}" y="${syB(4.32).toFixed(1)}" text-anchor="middle" font-size="8.8" font-weight="700" fill="${PAL.green}">Default ${fmtNum(defArm.closing_height_m, 2)} m</text>`;

  // Month-12 frost dieback callout
  const m12Sim = defArm.heights_6m_steps.find((p) => p.month === 12).height_m;
  const m12Obs = heightCsv.find((p) => p.month === 12).height;
  g += `<line x1="${sxB(12).toFixed(1)}" y1="${(syB(m12Sim) + 3).toFixed(1)}" x2="${sxB(12).toFixed(1)}" y2="${(syB(m12Obs) - 5).toFixed(1)}" stroke="${PAL.vermilion}" stroke-dasharray="3 2" stroke-width="1.2"/>`;
  g += `<line x1="${sxB(22).toFixed(1)}" y1="${syB(1.45).toFixed(1)}" x2="${(sxB(12) + 6).toFixed(1)}" y2="${syB(m12Obs).toFixed(1)}" stroke="${PAL.vermilion}" stroke-width="1.2" marker-end="url(#arr-dv)"/>`;
  g += `<text class="halo-sm" x="${sxB(22.5).toFixed(1)}" y="${syB(1.65).toFixed(1)}" font-size="8.9" font-weight="700" fill="${PAL.vermilion}">Month-12 frost</text>`;
  g += `<text class="halo-sm" x="${sxB(22.5).toFixed(1)}" y="${syB(1.12).toFixed(1)}" font-size="8.5" fill="${PAL.ink}">Obs 0.82 vs. 2.95 m</text>`;

  g += `<text x="${pb.x + pb.w / 2}" y="${pb.y + pb.h + 33}" text-anchor="middle" font-size="10.2" fill="${PAL.ink}">Months After Planting</text>`;
  g += `<text x="${pb.x - 28}" y="${pb.y + pb.h / 2}" text-anchor="middle" font-size="10.0" fill="${PAL.ink}" transform="rotate(-90 ${pb.x - 28} ${pb.y + pb.h / 2})">Mean Tree Height (m)</text>`;
  g += `<text x="${pb.x + pb.w / 2}" y="${pb.y + pb.h + 48}" text-anchor="middle" font-size="8.5" fill="${PAL.muted}">MERRA-2 post-closure T RMSE ${fmtNum(defArm.transpiration_rmse_vs_merra2_mm_day, 2)} mm d⁻¹</text>`;

  // ===== PANEL (c): Central Kalimantan Shorea (368-Tree Scatter + Exposed - Shaded 95% CI Strip) =====
  const sh1 = bio.axis_d_shorea_south_368.isolated_3x6_default.metrics;
  const sh2 = bio.axis_d_shorea_south_368.spatial_2d_light_default.metrics;
  const sh3 = bio.axis_d_shorea_south_368.spatial_2d_light_plastic.metrics;
  const trees = bio.axis_d_shorea_south_368.spatial_2d_light_plastic.trees;

  const pc = { x: 644, y: 36, w: 236, h: 176 };
  const xMinC = -1.2, xMaxC = 10.2;
  const yMinC = 0.0, yMaxC = 8.0;
  const sxC = (v) => pc.x + ((v - xMinC) / (xMaxC - xMinC)) * pc.w;
  const syC = (v) => pc.y + pc.h - ((v - yMinC) / (yMaxC - yMinC)) * pc.h;

  g += `<text x="${pc.x - 4}" y="${pc.y - 14}" font-size="11.4" font-weight="700" fill="${PAL.ink}">(c) Kalimantan <tspan font-style="italic">Shorea</tspan> (<tspan font-style="italic">N</tspan> = 368)</text>`;
  for (const xt of [0, 2, 4, 6, 8, 10]) {
    const gx = sxC(xt);
    g += `<line x1="${gx.toFixed(1)}" y1="${pc.y}" x2="${gx.toFixed(1)}" y2="${pc.y + pc.h}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pc.y + pc.h + 13}" text-anchor="middle" font-size="9.3" fill="${PAL.muted}">${xt}</text>`;
  }
  for (const yt of [0, 2, 4, 6, 8]) {
    const gy = syC(yt);
    if (yt > 0) g += `<line x1="${pc.x}" y1="${gy.toFixed(1)}" x2="${pc.x + pc.w}" y2="${gy.toFixed(1)}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${pc.x - 6}" y="${(gy + 3.4).toFixed(1)}" text-anchor="end" font-size="9.3" fill="${PAL.muted}">${yt}</text>`;
  }
  g += openAxes(pc.x, pc.y, pc.w, pc.h);
  // 1:1 reference line clipped to [0, 8]
  g += `<line x1="${sxC(0).toFixed(1)}" y1="${syC(0).toFixed(1)}" x2="${sxC(8).toFixed(1)}" y2="${syC(8).toFixed(1)}" stroke="${PAL.slate}" stroke-dasharray="4 3" stroke-width="1.1"/>`;
  g += `<text x="${sxC(7.05).toFixed(1)}" y="${syC(7.52).toFixed(1)}" text-anchor="end" font-size="8.4" fill="${PAL.slate}">1:1</text>`;

  // Plot all 368 individual trees (shaded first, exposed on top)
  for (const [obsDh, predDh, shaded] of trees) {
    if (shaded === 1) {
      g += `<circle cx="${sxC(obsDh).toFixed(1)}" cy="${syC(predDh).toFixed(1)}" r="2.2" fill="${PAL.blue}" fill-opacity="0.46"/>`;
    }
  }
  for (const [obsDh, predDh, shaded] of trees) {
    if (shaded === 0) {
      g += `<circle cx="${sxC(obsDh).toFixed(1)}" cy="${syC(predDh).toFixed(1)}" r="2.3" fill="${PAL.amberFill}" fill-opacity="0.62"/>`;
    }
  }
  // Inline scatter stats & exposed/shaded key
  g += `<text class="halo-sm" x="${pc.x + 6}" y="${pc.y + 12}" font-size="8.4" font-weight="700" fill="${PAL.green}">2D+Plastic: bias +${fmtNum(sh3.bias_m, 3)} m</text>`;
  g += `<text class="halo-sm" x="${pc.x + 6}" y="${pc.y + 23}" font-size="8.3" fill="${PAL.ink}">RMSE ${fmtNum(sh3.rmse_m, 2)} m · <tspan font-style="italic">r</tspan> = ${fmtNum(sh3.correlation, 2)}</text>`;
  g += `<circle cx="${pc.x + pc.w - 72}" cy="${pc.y + pc.h - 21}" r="3.0" fill="${PAL.amberFill}"/><text x="${pc.x + pc.w - 66}" y="${pc.y + pc.h - 18}" font-size="8.2" fill="${PAL.ink}">Exposed (140)</text>`;
  g += `<circle cx="${pc.x + pc.w - 72}" cy="${pc.y + pc.h - 9}" r="3.0" fill="${PAL.blue}"/><text x="${pc.x + pc.w - 66}" y="${pc.y + pc.h - 6}" font-size="8.2" fill="${PAL.ink}">Shaded (228)</text>`;

  g += `<text x="${pc.x + pc.w / 2}" y="${pc.y + pc.h + 26}" text-anchor="middle" font-size="9.6" fill="${PAL.ink}">Observed 3-yr Δ<tspan font-style="italic">H</tspan> (m)</text>`;
  g += `<text x="${pc.x - 26}" y="${pc.y + pc.h / 2}" text-anchor="middle" font-size="9.6" fill="${PAL.ink}" transform="rotate(-90 ${pc.x - 26} ${pc.y + pc.h / 2})">Predicted Δ<tspan font-style="italic">H</tspan> (m)</text>`;

  // Sub-strip (c2): Exposed - Shaded Contrast ± 95% CI dot-whisker
  const pc2 = { x: 678, y: 278, w: 196, h: 66 };
  const xMinCI = -1.0, xMaxCI = 0.08;
  const sxCI = (v) => pc2.x + ((v - xMinCI) / (xMaxCI - xMinCI)) * pc2.w;
  g += `<text x="${pc.x - 4}" y="${pc2.y - 8}" font-size="9.4" font-weight="700" fill="${PAL.ink}">Exposed − Shaded Contrast ± 1.96 SE (m)</text>`;
  for (const xt of [-0.9, -0.6, -0.3, 0.0]) {
    const gx = sxCI(xt);
    g += `<line x1="${gx.toFixed(1)}" y1="${pc2.y}" x2="${gx.toFixed(1)}" y2="${pc2.y + pc2.h}" stroke="${xt === 0 ? PAL.ink : PAL.grid}" stroke-width="${xt === 0 ? 1.0 : 0.7}"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pc2.y + pc2.h + 13}" text-anchor="middle" font-size="8.6" fill="${PAL.muted}">${fmtNum(xt, 1)}</text>`;
  }
  g += `<line x1="${pc2.x}" y1="${pc2.y + pc2.h}" x2="${pc2.x + pc2.w}" y2="${pc2.y + pc2.h}" stroke="${PAL.axis}" stroke-width="0.9"/>`;

  const contrasts = [
    { lbl: "Obs.", val: sh3.observed_contrast_exposed_minus_shaded_m, ci: 1.96 * sh3.se_observed_contrast_m, col: PAL.obs },
    { lbl: "1D", val: sh1.predicted_contrast_exposed_minus_shaded_m, ci: 1.96 * sh1.se_predicted_contrast_m, col: PAL.blue },
    { lbl: "2D", val: sh2.predicted_contrast_exposed_minus_shaded_m, ci: 1.96 * sh2.se_predicted_contrast_m, col: PAL.vermilion },
    { lbl: "2D+Pl.", val: sh3.predicted_contrast_exposed_minus_shaded_m, ci: 1.96 * sh3.se_predicted_contrast_m, col: PAL.green },
  ];
  contrasts.forEach((c, i) => {
    const cy = pc2.y + 10 + i * 15.5;
    const xM = sxCI(c.val);
    const xL = sxCI(c.val - c.ci);
    const xR = sxCI(c.val + c.ci);
    g += `<text x="${pc2.x - 6}" y="${(cy + 3.0).toFixed(1)}" text-anchor="end" font-size="8.6" font-weight="700" fill="${c.col}">${esc(c.lbl)}</text>`;
    g += `<line x1="${xL.toFixed(1)}" y1="${cy.toFixed(1)}" x2="${xR.toFixed(1)}" y2="${cy.toFixed(1)}" stroke="${c.col}" stroke-width="1.8"/>`;
    g += `<circle cx="${xM.toFixed(1)}" cy="${cy.toFixed(1)}" r="3.4" fill="${c.col}" stroke="#ffffff" stroke-width="0.8"/>`;
  });
  g += `<text x="${pc2.x + pc2.w / 2}" y="${pc2.y + pc2.h + 26}" text-anchor="middle" font-size="8.4" fill="${PAL.muted}">&lt; 0: shaded saplings gained more height</text>`;

  fs.writeFileSync(path.join(figDir, "fig3_site_diagnostics.svg"), svgWrap(W, H, g));
}

// ---------------------------------------------------------------------------
// FIGURE 4: 124-Outcome Empirical Skill Map (Compact Design A Beeswarm)
// Authored at W = 600 px so every glyph prints at >= 7.0 pt on A4 (465 pt width).
// Shares exact persistence/zero-change predicate with `03_validation.typ`.
// ---------------------------------------------------------------------------
function renderFig4Scoreboard() {
  const W = 600;

  const classify = (o) => {
    if (o.includes("daily evapotranspiration, tower weather")) return "PLUMBER2 ET, tower";
    if (o.includes("daily evapotranspiration")) return "PLUMBER2 ET, reanalysis";
    if (/^(GA_|NC_|SC_)/.test(o)) return "USCRN 5 cm moisture";
    if (o.includes("PAR") || o.includes("Fair Hill") || o.includes("WA38") || o.includes("seu-nico-light")) return "Canopy optics & PAR";
    if (o.includes("leaf light") || o.includes("grass") || o.includes("Trema initial") || o.includes("Trema light") || o.includes("Trema dark") || o.includes("Low-light leaf")) return "Leaf physiology & CO₂";
    if (o.includes("height_m") || o.includes("collar_cm") || o.includes("crown_m2") || o.includes("Trema year-three") || o.includes("shorea-macrophylla") || o.includes("Caxiuanã") || o.includes("debarked stem")) return "Tropical growth & allom.";
    if (o.includes("diameter increment") || o.includes("fia-nj") || o.includes("fia-stands") || o.includes("fia-ne") || o.includes("fia-ingrowth")) return "USDA FIA stands & cohorts";
    if (o.includes("survival") || o.includes("old pines") || o.includes("old pine")) return "Planting & pine survival";
    return "Pollination, litter & runoff";
  };

  const domainOrder = [
    "PLUMBER2 ET, tower",
    "PLUMBER2 ET, reanalysis",
    "USCRN 5 cm moisture",
    "Canopy optics & PAR",
    "Leaf physiology & CO₂",
    "Tropical growth & allom.",
    "USDA FIA stands & cohorts",
    "Planting & pine survival",
    "Pollination, litter & runoff",
  ];

  // Canonical site-history/no-change baseline predicate (identical to `03_validation.typ`).
  const persistenceBaselines = new Set([
    "tower_yesterday",
    "tower_climatology",
    "fixed_initial",
    "previous_interval",
    "persistence",
    "prior_trend",
    "same_level_2016",
    "persist_year_one",
    "pooled_early_survival",
    "no_change",
    "no_losses",
    "no_further_loss",
  ]);

  const classColor = {
    computed: PAL.green,
    calibrated: PAL.blue,
    stated: PAL.amberFill,
  };

  const groups = Object.fromEntries(domainOrder.map((d) => [d, []]));
  for (const r of sb.rows) {
    groups[classify(r.outcome)].push(r);
  }

  // Horizontal coordinates: left gutter for ratios < 0.25x, `//` break, then log2 axis [0.25x .. 9.5x]
  const gutterX = 174;
  const breakX = 191;
  const xStart = 207;
  const xEnd = 582;
  const logMin = -2.0;  // 0.25x
  const logMax = 3.25;  // ~9.5x
  const sx = (lv) => xStart + ((lv - logMin) / (logMax - logMin)) * (xEnd - xStart);
  const zeroX = sx(0);

  // Pack each domain row using exact circle-collision beeswarm to determine dynamic row heights
  const rowLayouts = domainOrder.map((dom) => {
    const rows = groups[dom];
    const scored = rows
      .filter((r) => r.engine_rmse != null && r.best_baseline_rmse != null && r.best_baseline_rmse > 0)
      .map((r) => {
        const rawRatio = r.engine_rmse / r.best_baseline_rmse;
        const clamped = rawRatio < 0.25;
        const lv = clamped ? logMin : Math.min(logMax, Math.log2(rawRatio));
        const px = clamped ? gutterX : sx(lv);
        const radius = (r.n || 1) < 20 ? 2.05 : 3.25;
        const isPers = persistenceBaselines.has(r.best_baseline);
        return { r, rawRatio, clamped, px, radius, isPers };
      })
      .sort((a, b) => a.px - b.px || b.radius - a.radius);

    const placed = [];
    for (const pt of scored) {
      let bestDy = 0;
      for (let step = 0; step <= 48; step++) {
        const dy = step === 0 ? 0 : (step % 2 === 1 ? 1 : -1) * Math.ceil(step / 2) * 0.7;
        let collides = false;
        for (const o of placed) {
          const minSep = pt.radius + o.radius + 0.9;
          if (Math.hypot(pt.px - o.px, dy - o.dy) < minSep) {
            collides = true;
            break;
          }
        }
        if (!collides) {
          bestDy = dy;
          break;
        }
      }
      placed.push({ ...pt, dy: bestDy });
    }
    const maxExtent = placed.reduce((m, p) => Math.max(m, Math.abs(p.dy) + p.radius), 4.0);
    const h = Math.max(17.5, Math.ceil(maxExtent * 2 + 6.5));
    const countLabel = placed.length === rows.length ? `${rows.length}` : `${placed.length}/${rows.length}`;
    return { dom, countLabel, placed, h };
  });

  const topY = 30;
  let curY = topY;
  for (const rl of rowLayouts) {
    rl.y0 = curY;
    rl.cy = curY + rl.h / 2;
    curY += rl.h;
  }
  const plotBot = curY + 2;
  const H = Math.ceil(plotBot + 42);
  const bc = sb.summary.by_class;

  let g = "";

  // Single-line compact legend at top (every glyph >= 6.8 pt at 465 pt print width!)
  g += `<circle cx="9" cy="13.5" r="3.2" fill="${PAL.green}"/><text x="15.5" y="16.5" font-size="8.6" fill="${PAL.ink}">Computed (${bc.computed.rows})</text>`;
  g += `<circle cx="91" cy="13.5" r="3.2" fill="${PAL.blue}"/><text x="97.5" y="16.5" font-size="8.6" fill="${PAL.ink}">Calibrated (${bc.calibrated.rows})</text>`;
  g += `<circle cx="177" cy="13.5" r="3.2" fill="${PAL.amberFill}"/><text x="183.5" y="16.5" font-size="8.6" fill="${PAL.ink}">Stated (${bc.stated.rows})</text>`;
  g += `<line x1="242" y1="7" x2="242" y2="20" stroke="${PAL.grid}" stroke-width="1.0"/>`;
  g += `<circle cx="252" cy="13.5" r="3.1" fill="${PAL.obs}"/><text x="259" y="16.5" font-size="8.6" fill="${PAL.ink}">Other / transfer.</text>`;
  g += `<circle cx="348" cy="13.5" r="3.0" fill="#ffffff" stroke="${PAL.obs}" stroke-width="1.45"/><text x="355" y="16.5" font-size="8.6" fill="${PAL.ink}">Site-history / no-change</text>`;
  g += `<line x1="484" y1="7" x2="484" y2="20" stroke="${PAL.grid}" stroke-width="1.0"/>`;
  g += `<circle cx="495" cy="13.5" r="2.05" fill="${PAL.slate}"/><text x="501" y="16.5" font-size="8.5" fill="${PAL.muted}"><tspan font-style="italic">n</tspan>&lt;20</text>`;
  g += `<circle cx="541" cy="13.5" r="3.25" fill="${PAL.slate}"/><text x="548" y="16.5" font-size="8.5" fill="${PAL.muted}"><tspan font-style="italic">n</tspan>≥20</text>`;

  // Subtle vertical reference hairlines (no dashed clutter, no ±10% band, no zebra stripes)
  g += `<line x1="${gutterX}" y1="${topY}" x2="${gutterX}" y2="${plotBot}" stroke="#eef2ef" stroke-width="0.7"/>`;
  const ticks = [
    { lv: -2, lbl: "¼×" },
    { lv: -1, lbl: "½×" },
    { lv: 0, lbl: "1×" },
    { lv: 1, lbl: "2×" },
    { lv: 2, lbl: "4×" },
    { lv: 3, lbl: "8×" },
  ];
  for (const t of ticks) {
    const gx = sx(t.lv);
    g += `<line x1="${gx.toFixed(1)}" y1="${topY}" x2="${gx.toFixed(1)}" y2="${plotBot}" stroke="${t.lv === 0 ? PAL.ink : "#e7ece9"}" stroke-width="${t.lv === 0 ? 1.15 : 0.75}"/>`;
  }

  // Row guide lines, domain labels with `(k)` count, and non-overlapping beeswarm dots
  const ptLookup = new Map();
  for (const rl of rowLayouts) {
    g += `<line x1="166" y1="${rl.cy.toFixed(1)}" x2="${xEnd}" y2="${rl.cy.toFixed(1)}" stroke="#f2f5f3" stroke-width="0.75"/>`;
    g += `<text x="159" y="${(rl.cy + 3.2).toFixed(1)}" text-anchor="end" font-size="9.2" fill="${PAL.ink}">${esc(rl.dom)} <tspan fill="${PAL.muted}">(${rl.countLabel})</tspan></text>`;

    // Draw standard dots before small dots so tiny markers stay visible
    const ordered = [...rl.placed].sort((a, b) => b.radius - a.radius);
    for (const pt of ordered) {
      const col = classColor[pt.r.class] || PAL.slate;
      const py = rl.cy + pt.dy;
      ptLookup.set(pt.r.outcome, { x: pt.px, y: py, r: pt.radius });
      if (pt.isPers) {
        g += `<circle cx="${pt.px.toFixed(1)}" cy="${py.toFixed(1)}" r="${pt.radius.toFixed(2)}" fill="#ffffff" stroke="${col}" stroke-width="1.45"/>`;
      } else {
        g += `<circle cx="${pt.px.toFixed(1)}" cy="${py.toFixed(1)}" r="${pt.radius.toFixed(2)}" fill="${col}" fill-opacity="0.88" stroke="#ffffff" stroke-width="0.55"/>`;
      }
    }
  }

  // Bottom horizontal axis with explicit `//` break between `<¼×` gutter and `¼×`
  g += `<line x1="166" y1="${plotBot}" x2="${breakX - 3.5}" y2="${plotBot}" stroke="${PAL.axis}" stroke-width="0.95"/>`;
  g += `<line x1="${breakX + 3.5}" y1="${plotBot}" x2="${xEnd}" y2="${plotBot}" stroke="${PAL.axis}" stroke-width="0.95"/>`;
  g += `<line x1="${breakX - 4}" y1="${plotBot + 3.5}" x2="${breakX - 1}" y2="${plotBot - 3.5}" stroke="${PAL.axis}" stroke-width="0.95"/>`;
  g += `<line x1="${breakX + 0.5}" y1="${plotBot + 3.5}" x2="${breakX + 3.5}" y2="${plotBot - 3.5}" stroke="${PAL.axis}" stroke-width="0.95"/>`;

  g += `<text x="${gutterX}" y="${plotBot + 14}" text-anchor="middle" font-size="8.6" fill="${PAL.muted}">&lt;¼×</text>`;
  for (const t of ticks) {
    const gx = sx(t.lv);
    g += `<text x="${gx.toFixed(1)}" y="${plotBot + 14}" text-anchor="middle" font-size="9.2" font-weight="${t.lv === 0 ? "700" : "400"}" fill="${t.lv === 0 ? PAL.ink : PAL.muted}">${esc(t.lbl)}</text>`;
  }
  g += `<text x="${zeroX.toFixed(1)}" y="${plotBot + 30}" text-anchor="middle" font-size="9.2" fill="${PAL.muted}">◂ EcoSim lower error  ·  baseline lower error ▸</text>`;

  // Helper: circled ink badge (a)-(d) tied to Table 5 rows
  const badge = (letter, bx, by, tx, ty) => {
    g += `<line x1="${bx.toFixed(1)}" y1="${by.toFixed(1)}" x2="${tx.toFixed(1)}" y2="${ty.toFixed(1)}" stroke="${PAL.ink}" stroke-width="0.8"/>`;
    g += `<circle cx="${bx.toFixed(1)}" cy="${by.toFixed(1)}" r="5.6" fill="${PAL.ink}"/>`;
    g += `<text x="${bx.toFixed(1)}" y="${(by + 3.1).toFixed(1)}" text-anchor="middle" font-size="8.6" font-weight="700" fill="#ffffff">${letter}</text>`;
  };

  // Circled (a)-(d) callouts anchored to exact dot coordinates from `scoreboard.json`
  const pUscrn = ptLookup.get("GA_Brunswick_23_S");
  if (pUscrn) badge("a", pUscrn.x - 24, pUscrn.y - 3, pUscrn.x - 5, pUscrn.y - 0.5);

  const pVicosa = ptLookup.get("seu-nico-light (development) canopy openness, nothing fitted");
  if (pVicosa) badge("b", pVicosa.x - 24, pVicosa.y + 11, pVicosa.x - 4, pVicosa.y + 2);

  const pFiaDbh = ptLookup.get("West Virginia, Appalachian hardwoods diameter increment between two visits");
  if (pFiaDbh) badge("c", pFiaDbh.x + 14, pFiaDbh.y + 15, pFiaDbh.x + 3, pFiaDbh.y + 3);

  const pFiaNj = ptLookup.get("fia-nj (held_out) live AGB carbon change");
  if (pFiaNj) badge("d", pFiaNj.x + 26, pFiaNj.y - 10, pFiaNj.x + 4, pFiaNj.y - 2);

  // Two quiet italic gray tags for intentional scope exclusions named in Section 3.2
  const pFrPue = ptLookup.get("FR-Pue daily evapotranspiration, tower weather");
  if (pFrPue) {
    g += `<line x1="${(pFrPue.x + 13).toFixed(1)}" y1="${pFrPue.y.toFixed(1)}" x2="${(pFrPue.x + 4.5).toFixed(1)}" y2="${pFrPue.y.toFixed(1)}" stroke="${PAL.slate}" stroke-width="0.7"/>`;
    g += `<text class="halo-sm" x="${(pFrPue.x + 16).toFixed(1)}" y="${(pFrPue.y + 3.0).toFixed(1)}" font-size="8.3" font-style="italic" fill="${PAL.muted}">FR-Pue (dry)</text>`;
  }
  const pCo2 = ptLookup.get("Quebec grass, light-only engine");
  if (pCo2) {
    g += `<line x1="${(pCo2.x + 12).toFixed(1)}" y1="${pCo2.y.toFixed(1)}" x2="${(pCo2.x + 3.5).toFixed(1)}" y2="${pCo2.y.toFixed(1)}" stroke="${PAL.slate}" stroke-width="0.7"/>`;
    g += `<text class="halo-sm" x="${(pCo2.x + 15).toFixed(1)}" y="${(pCo2.y + 3.0).toFixed(1)}" font-size="8.5" font-style="italic" fill="${PAL.muted}">CO₂ grass</text>`;
  }

  fs.writeFileSync(path.join(figDir, "fig4_scoreboard.svg"), svgWrap(W, H, g));
}

// ---------------------------------------------------------------------------
// FIGURE 5: Site-Scale Counterfactual Studies (Cases A & B Combined 3-Panel Composite)
// (a) Case A Plant-Available Water (paw_mm) over 36 mo showing 0 mm wilting cliff & 10x k_om band
// (b) Case A 2x2 Vector Parallelogram: Leached N vs Closing Live C
// (c) Case B Courtyard 7-Day Volumetric Water Fate (Liters) exposing 3,480 L -> +2.3 L futility
// ---------------------------------------------------------------------------
function renderFig5SiteCounterfactuals() {
  const W = 900;
  const H = 352;
  const ca = cases.case_a_restoration;
  const low = ca.sensitivity_k_om.meta_analytic_low;
  const high = ca.sensitivity_k_om.high_organic_sand;
  const last = (b) => b.series[b.series.length - 1];

  const cb = cases.case_b_courtyard;
  const sens = cb.sensitivity_mulch_shield;
  const cbBare = last(cb.baseline_bare_soil);
  const cbMulch = last(cb.intervention_mulched);
  const cbIrr = last(cb.intervention_mulched_irrigated);
  const cbM35 = last(sens.conservative_35pct.intervention_mulched);
  const cbM65 = last(sens.full_cover_65pct.intervention_mulched);

  let g = `
  <defs>
    <marker id="arr-sn" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5.8" markerHeight="5.8" orient="auto">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.green}"/>
    </marker>
    <marker id="arr-am" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5.2" markerHeight="5.2" orient="auto">
      <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="${PAL.blue}"/>
    </marker>
  </defs>
  `;

  // ===== PANEL (a): Case A Plant-Available Water (paw_mm, 0–36 mo) =====
  const pa = { x: 48, y: 38, w: 244, h: 232 };
  const sxA = (m) => pa.x + (m / 36) * pa.w;
  const syA = (v) => pa.y + pa.h - (v / 50) * pa.h;
  const polyA = (pts) => pts.map(([x, y]) => `${sxA(x).toFixed(1)},${syA(y).toFixed(1)}`).join(" ");

  g += `<text x="${pa.x - 4}" y="${pa.y - 14}" font-size="11.2" font-weight="700" fill="${PAL.ink}">(a) Case A: Plant-Available Water</text>`;
  for (let m = 0; m <= 36; m += 6) {
    const gx = sxA(m);
    if (m > 0) g += `<line x1="${gx.toFixed(1)}" y1="${pa.y}" x2="${gx.toFixed(1)}" y2="${pa.y + pa.h}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pa.y + pa.h + 15}" text-anchor="middle" font-size="9.5" fill="${PAL.muted}">${m}</text>`;
  }
  for (let y = 0; y <= 40; y += 10) {
    const gy = syA(y);
    if (y > 0) g += `<line x1="${pa.x}" y1="${gy.toFixed(1)}" x2="${pa.x + pa.w}" y2="${gy.toFixed(1)}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${pa.x - 6}" y="${(gy + 3.4).toFixed(1)}" text-anchor="end" font-size="9.5" fill="${PAL.muted}">${y}</text>`;
  }
  g += openAxes(pa.x, pa.y, pa.w, pa.h);

  const hiPaw = high.intervention_amended_mulched_day1_n.series.map((p) => [p.month, p.paw_mm]);
  const defPaw = ca.intervention_amended_mulched_day1_n.series.map((p) => [p.month, p.paw_mm]);
  const loPaw = low.intervention_amended_mulched_day1_n.series.map((p) => [p.month, p.paw_mm]);
  const basePaw = ca.baseline_degraded_sand.series.map((p) => [p.month, p.paw_mm]);

  g += `<polygon points="${bandPolygon(hiPaw, loPaw, sxA, syA)}" fill="${PAL.green}" fill-opacity="0.22"/>`;
  g += `<polyline fill="none" stroke="${PAL.blue}" stroke-width="1.3" stroke-dasharray="3 2" points="${polyA(hiPaw)}"/>`;
  g += `<polyline fill="none" stroke="${PAL.green}" stroke-width="2.1" points="${polyA(defPaw)}"/>`;
  g += `<polyline fill="none" stroke="${PAL.vermilion}" stroke-width="1.9" stroke-dasharray="5 3" points="${polyA(basePaw)}"/>`;

  // Highlight all 6 dry-season 0 mm quarterly snapshots (months 6, 9, 18, 21, 30, 33)
  for (const m of [6, 9, 18, 21, 30, 33]) {
    g += `<circle cx="${sxA(m).toFixed(1)}" cy="${syA(0).toFixed(1)}" r="2.8" fill="${PAL.vermilion}" stroke="#ffffff" stroke-width="0.75"/>`;
  }
  g += `<text class="halo" x="${sxA(19.5).toFixed(1)}" y="${(syA(0) - 8).toFixed(1)}" text-anchor="middle" font-size="8.2" font-weight="700" fill="${PAL.vermilion}">0 mm floor (6/6 dry)</text>`;

  // Clean inline top key matching Day-1 N prose means (15.0 vs. 10.7 mm)
  g += `<line x1="${pa.x + 8}" y1="${pa.y + 8}" x2="${pa.x + 24}" y2="${pa.y + 8}" stroke="${PAL.green}" stroke-width="2.2"/><text x="${pa.x + 28}" y="${pa.y + 11}" font-size="8.4" fill="${PAL.ink}">Amend+Mulch (Day-1 N · ${fmtNum(ca.intervention_amended_mulched_day1_n.time_mean_paw_mm, 1)} mm)</text>`;
  g += `<line x1="${pa.x + 8}" y1="${pa.y + 21}" x2="${pa.x + 24}" y2="${pa.y + 21}" stroke="${PAL.vermilion}" stroke-width="1.9" stroke-dasharray="4 2"/><text x="${pa.x + 28}" y="${pa.y + 24}" font-size="8.4" fill="${PAL.ink}">Degraded sand (mean ${fmtNum(ca.baseline_degraded_sand.time_mean_paw_mm, 1)} mm)</text>`;

  g += `<text x="${pa.x + pa.w / 2}" y="${pa.y + pa.h + 34}" text-anchor="middle" font-size="10.0" fill="${PAL.ink}">Months Since Planting</text>`;
  g += `<text x="14" y="${pa.y + pa.h / 2}" text-anchor="middle" font-size="10.0" fill="${PAL.ink}" transform="rotate(-90 14 ${pa.y + pa.h / 2})">Plant-Available Water (mm)</text>`;

  // ===== PANEL (b): Case A 2x2 Tradeoff Parallelogram (Leached N vs Closing Live C) =====
  const pb = { x: 358, y: 38, w: 230, h: 232 };
  const xMinB = 73, xMaxB = 101;
  const yMinB = 6, yMaxB = 21.5;
  const sxB = (v) => pb.x + ((v - xMinB) / (xMaxB - xMinB)) * pb.w;
  const syB = (v) => pb.y + pb.h - ((v - yMinB) / (yMaxB - yMinB)) * pb.h;

  g += `<text x="${pb.x - 4}" y="${pb.y - 14}" font-size="11.2" font-weight="700" fill="${PAL.ink}">(b) Case A: 2×2 C vs. N Tradeoff</text>`;
  for (const xt of [75, 80, 85, 90, 95, 100]) {
    const gx = sxB(xt);
    g += `<line x1="${gx.toFixed(1)}" y1="${pb.y}" x2="${gx.toFixed(1)}" y2="${pb.y + pb.h}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pb.y + pb.h + 15}" text-anchor="middle" font-size="9.5" fill="${PAL.muted}">${xt}</text>`;
  }
  for (const yt of [8, 12, 16, 20]) {
    const gy = syB(yt);
    g += `<line x1="${pb.x}" y1="${gy.toFixed(1)}" x2="${pb.x + pb.w}" y2="${gy.toFixed(1)}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${pb.x - 6}" y="${(gy + 3.4).toFixed(1)}" text-anchor="end" font-size="9.5" fill="${PAL.muted}">${yt}</text>`;
  }
  g += openAxes(pb.x, pb.y, pb.w, pb.h);

  const corner = (key) => ({
    xDef: last(ca[key]).leached_n_kg_ha,
    yDef: last(ca[key]).live_c_mg_ha,
    xLo: last(low[key]).leached_n_kg_ha,
    yLo: last(low[key]).live_c_mg_ha,
    xHi: last(high[key]).leached_n_kg_ha,
    yHi: last(high[key]).live_c_mg_ha,
  });
  const c00 = corner("baseline_degraded_sand");
  const c01 = corner("baseline_degraded_sand_split_n");
  const c10 = corner("intervention_amended_mulched_day1_n");
  const c11 = corner("intervention_amended_mulched_split_n");

  // Subtle shaded "better" direction indicator in top-left corner
  g += `<text x="${pb.x + 8}" y="${pb.y + 13}" font-size="8.4" font-weight="700" fill="${PAL.green}">↖ More live C, less N lost</text>`;

  // 2x2 factorial vector arrows
  // Dominant Split-N arrows (thick green!)
  g += `<line x1="${(sxB(c00.xDef) - 5).toFixed(1)}" y1="${(syB(c00.yDef) - 4).toFixed(1)}" x2="${(sxB(c01.xDef) + 6).toFixed(1)}" y2="${(syB(c01.yDef) + 5).toFixed(1)}" stroke="${PAL.green}" stroke-width="2.4" marker-end="url(#arr-sn)"/>`;
  g += `<line x1="${(sxB(c10.xDef) - 5).toFixed(1)}" y1="${(syB(c10.yDef) - 4).toFixed(1)}" x2="${(sxB(c11.xDef) + 6).toFixed(1)}" y2="${(syB(c11.yDef) + 5).toFixed(1)}" stroke="${PAL.green}" stroke-width="1.6" stroke-dasharray="4 2" marker-end="url(#arr-sn)"/>`;
  // Amend+Mulch shifts (blue)
  g += `<line x1="${sxB(c00.xDef).toFixed(1)}" y1="${(syB(c00.yDef) - 6).toFixed(1)}" x2="${sxB(c10.xDef).toFixed(1)}" y2="${(syB(c10.yDef) + 7).toFixed(1)}" stroke="${PAL.blue}" stroke-width="1.6" marker-end="url(#arr-am)"/>`;
  g += `<line x1="${(sxB(c01.xDef) - 3).toFixed(1)}" y1="${(syB(c01.yDef) - 5).toFixed(1)}" x2="${(sxB(c11.xDef) + 4).toFixed(1)}" y2="${(syB(c11.yDef) + 6).toFixed(1)}" stroke="${PAL.blue}" stroke-width="1.6" marker-end="url(#arr-am)"/>`;

  // Draw k_om sensitivity ranges for amended arms (crossbar connecting low -> high k_om)
  for (const [pt, col] of [[c10, PAL.blue], [c11, PAL.green]]) {
    g += `<line x1="${sxB(pt.xLo).toFixed(1)}" y1="${syB(pt.yLo).toFixed(1)}" x2="${sxB(pt.xHi).toFixed(1)}" y2="${syB(pt.yHi).toFixed(1)}" stroke="${col}" stroke-width="3.2" stroke-opacity="0.38" stroke-linecap="round"/>`;
    g += `<circle cx="${sxB(pt.xLo).toFixed(1)}" cy="${syB(pt.yLo).toFixed(1)}" r="2.6" fill="${col}" fill-opacity="0.6"/>`;
    g += `<circle cx="${sxB(pt.xHi).toFixed(1)}" cy="${syB(pt.yHi).toFixed(1)}" r="2.6" fill="${col}" fill-opacity="0.6"/>`;
  }

  // Four default factorial corner nodes computed live from `cases.json` (zero arrow overlap!)
  const nodes = [
    { pt: c00, col: PAL.vermilion, tx: sxB(95.2), ty: syB(7.45), anchor: "end", t1: "Sand · Day-1 N", t2: `${fmtNum(c00.yDef, 1)} Mg C · ${Math.round(c00.xDef)}% N lost`, lead: false },
    { pt: c10, col: PAL.blue, tx: sxB(91.5), ty: syB(9.95), anchor: "end", t1: "Amend · Day-1 N", t2: `${fmtNum(c10.yLo, 1)}–${fmtNum(c10.yHi, 1)} Mg C`, lead: true },
    { pt: c01, col: PAL.amber, tx: sxB(82.4), ty: syB(15.05), anchor: "end", t1: "Sand · Split N", t2: `${fmtNum(c01.yDef, 1)} (inv.)`, lead: true },
    { pt: c11, col: PAL.green, tx: sxB(83.6), ty: syB(18.65), anchor: "start", t1: "Amend · Split N", t2: `${fmtNum(c11.yLo, 1)}–${fmtNum(c11.yHi, 1)} Mg C`, lead: false },
  ];
  for (const n of nodes) {
    const cx = sxB(n.pt.xDef), cy = syB(n.pt.yDef);
    if (n.lead) {
      g += `<line x1="${cx.toFixed(1)}" y1="${cy.toFixed(1)}" x2="${(n.tx + 2).toFixed(1)}" y2="${(n.ty - 2).toFixed(1)}" stroke="${n.col}" stroke-width="0.9" stroke-opacity="0.7"/>`;
    }
    g += `<circle cx="${cx.toFixed(1)}" cy="${cy.toFixed(1)}" r="5.2" fill="${n.col}" stroke="#ffffff" stroke-width="1.2"/>`;
    g += `<text class="halo-sm" x="${n.tx.toFixed(1)}" y="${n.ty.toFixed(1)}" text-anchor="${n.anchor}" font-size="8.5" font-weight="700" fill="${n.col}">${esc(n.t1)}</text>`;
    g += `<text class="halo-sm" x="${n.tx.toFixed(1)}" y="${(n.ty + 10.2).toFixed(1)}" text-anchor="${n.anchor}" font-size="7.9" fill="${PAL.muted}">${esc(n.t2)}</text>`;
  }
  // Place dominant Split-N arrow callout cleanly in open upper-right quadrant!
  g += `<text class="halo" x="${sxB(91.6).toFixed(1)}" y="${syB(14.55).toFixed(1)}" text-anchor="start" font-size="8.6" font-weight="700" fill="${PAL.green}">Split N:</text>`;
  g += `<text class="halo" x="${sxB(91.6).toFixed(1)}" y="${syB(13.45).toFixed(1)}" text-anchor="start" font-size="8.4" font-weight="700" fill="${PAL.green}">+${fmtNum(c01.yDef - c00.yDef, 1)} Mg C</text>`;

  g += `<text x="${pb.x + pb.w / 2}" y="${pb.y + pb.h + 34}" text-anchor="middle" font-size="10.0" fill="${PAL.ink}">Cumulative Leached N (kg N ha⁻¹)</text>`;
  g += `<text x="${pb.x - 28}" y="${pb.y + pb.h / 2}" text-anchor="middle" font-size="10.0" fill="${PAL.ink}" transform="rotate(-90 ${pb.x - 28} ${pb.y + pb.h / 2})">Closing Live Carbon (Mg C ha⁻¹)</text>`;

  // ===== PANEL (c): Case B Courtyard Volumetric Water Fate (7 Winter Days, Liters) =====
  const pc = { x: 644, y: 38, w: 236, h: 232 };
  const maxL = 5600;
  const sxC = (v) => pc.x + (v / maxL) * pc.w;

  g += `<text x="${pc.x - 4}" y="${pc.y - 14}" font-size="11.2" font-weight="700" fill="${PAL.ink}">(c) Case B: 7-Day Courtyard Fate</text>`;
  for (const lt of [0, 1000, 2000, 3000, 4000, 5000]) {
    const gx = sxC(lt);
    if (lt > 0) g += `<line x1="${gx.toFixed(1)}" y1="${pc.y}" x2="${gx.toFixed(1)}" y2="${pc.y + pc.h}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pc.y + pc.h + 15}" text-anchor="middle" font-size="9.2" fill="${PAL.muted}">${lt === 0 ? "0" : `${lt / 1000}k`}</text>`;
  }
  g += openAxes(pc.x, pc.y, pc.w, pc.h);

  const bareE = cbBare.soil_evap_m3 * 1000;
  const bareT = cbBare.transpiration_m3 * 1000;
  const mulE = cbMulch.soil_evap_m3 * 1000;
  const mulT = cbMulch.transpiration_m3 * 1000;
  const mulE35 = cbM35.soil_evap_m3 * 1000;
  const mulE65 = cbM65.soil_evap_m3 * 1000;
  const irrE = cbIrr.soil_evap_m3 * 1000;
  const irrT = cbIrr.transpiration_m3 * 1000;
  const irrIn = cbIrr.irrigation_m3 * 1000;

  // Row 1: Bare Soil
  const y1 = pc.y + 28;
  g += `<text x="${pc.x + 2}" y="${y1 - 6}" font-size="9.4" font-weight="700" fill="${PAL.ink}">Bare Soil  <tspan font-weight="400" fill="${PAL.muted}">(T/ET = ${fmtNum(cbBare.t_over_et_pct, 1)}%)</tspan></text>`;
  g += `<rect x="${pc.x}" y="${y1}" width="${(sxC(bareE) - pc.x).toFixed(1)}" height="22" rx="2" fill="${PAL.vermilion}" fill-opacity="0.82"/>`;
  g += `<rect x="${sxC(bareE).toFixed(1)}" y="${y1}" width="${(sxC(bareE + bareT) - sxC(bareE)).toFixed(1)}" height="22" fill="${PAL.green}"/>`;
  g += `<text x="${(pc.x + (sxC(bareE) - pc.x) / 2).toFixed(1)}" y="${y1 + 14.5}" text-anchor="middle" font-size="8.9" font-weight="700" fill="#ffffff">${fmtInt(bareE)} L bare evap.</text>`;
  g += `<text class="halo-sm" x="${(sxC(bareE + bareT) - 2).toFixed(1)}" y="${y1 + 34}" text-anchor="end" font-size="8.2" font-weight="700" fill="${PAL.green}">T: ${fmtNum(bareT, 0)} L</text>`;

  // Row 2: Surface Mulch + 35-65% sensitivity whisker
  const y2 = pc.y + 92;
  g += `<text x="${pc.x + 2}" y="${y2 - 6}" font-size="9.4" font-weight="700" fill="${PAL.ink}">Surface Mulch  <tspan font-weight="400" fill="${PAL.muted}">(T/ET = ${fmtNum(cbMulch.t_over_et_pct, 1)}%)</tspan></text>`;
  g += `<rect x="${pc.x}" y="${y2}" width="${(sxC(mulE) - pc.x).toFixed(1)}" height="22" rx="2" fill="${PAL.green}" fill-opacity="0.78"/>`;
  g += `<rect x="${sxC(mulE).toFixed(1)}" y="${y2}" width="${(sxC(mulE + mulT) - sxC(mulE)).toFixed(1)}" height="22" fill="${PAL.ink}"/>`;
  // Sensitivity bracket whisker on mulch evaporation (1,966 - 3,453 L)
  g += `<line x1="${sxC(mulE65).toFixed(1)}" y1="${y2 + 11}" x2="${sxC(mulE35).toFixed(1)}" y2="${y2 + 11}" stroke="${PAL.ink}" stroke-width="1.9"/>`;
  g += `<line x1="${sxC(mulE65).toFixed(1)}" y1="${y2 + 5}" x2="${sxC(mulE65).toFixed(1)}" y2="${y2 + 17}" stroke="${PAL.ink}" stroke-width="1.9"/>`;
  g += `<line x1="${sxC(mulE35).toFixed(1)}" y1="${y2 + 5}" x2="${sxC(mulE35).toFixed(1)}" y2="${y2 + 17}" stroke="${PAL.ink}" stroke-width="1.9"/>`;
  g += `<text class="halo-sm" x="${(sxC(mulE35) + 5).toFixed(1)}" y="${y2 + 14}" font-size="8.4" font-weight="700" fill="${PAL.green}">−${fmtInt(bareE - mulE)} L</text>`;
  g += `<text x="${pc.x + 2}" y="${y2 + 34}" font-size="8.2" fill="${PAL.muted}">Evap ${fmtInt(mulE)} L (35–65% shield: ${fmtInt(mulE65)}–${fmtInt(mulE35)} L)</text>`;

  // Row 3: Mulch + 3,480 L Winter Irrigation (stark futility bar!)
  const y3 = pc.y + 158;
  g += `<text x="${pc.x + 2}" y="${y3 - 6}" font-size="9.4" font-weight="700" fill="${PAL.ink}">Mulch + Winter Irrigation</text>`;
  g += `<rect x="${pc.x}" y="${y3}" width="${(sxC(irrE) - pc.x).toFixed(1)}" height="18" rx="2" fill="${PAL.green}" fill-opacity="0.62"/>`;
  g += `<rect x="${sxC(irrE).toFixed(1)}" y="${y3}" width="${(sxC(irrE + irrT) - sxC(irrE)).toFixed(1)}" height="18" fill="${PAL.ink}"/>`;
  g += `<text x="${(sxC(irrE + irrT) + 5).toFixed(1)}" y="${y3 + 12.5}" font-size="8.2" fill="${PAL.ink}">ET ${fmtInt(irrE + irrT)} L</text>`;
  // Applied Irrigation Input bar right underneath!
  g += `<rect x="${pc.x}" y="${y3 + 23}" width="${(sxC(irrIn) - pc.x).toFixed(1)}" height="17" rx="2" fill="${PAL.blueTint}" stroke="${PAL.blue}" stroke-width="1.3" stroke-dasharray="4 2"/>`;
  g += `<text x="${(pc.x + (sxC(irrIn) - pc.x) / 2).toFixed(1)}" y="${y3 + 34.5}" text-anchor="middle" font-size="8.6" font-weight="700" fill="${PAL.blue}">${fmtInt(irrIn)} L applied</text>`;
  const cbI35 = last(sens.conservative_35pct.intervention_mulched_irrigated);
  const cbI65 = last(sens.full_cover_65pct.intervention_mulched_irrigated);
  const gppGainA = ((cbI35.gpp_mol_c - cbM35.gpp_mol_c) / cbM35.gpp_mol_c) * 100;
  const gppGainB = ((cbI65.gpp_mol_c - cbM65.gpp_mol_c) / cbM65.gpp_mol_c) * 100;
  const gppLo = Math.min(gppGainA, gppGainB);
  const gppHi = Math.max(gppGainA, gppGainB);
  g += `<text x="${pc.x + 2}" y="${y3 + 53}" font-size="8.4" font-weight="700" fill="${PAL.blue}">→ only +${fmtNum(irrT - mulT, 1)} L transp. (+${fmtNum(gppLo, 1)}–${fmtNum(gppHi, 1)}% GPP)</text>`;

  g += `<text x="${pc.x + pc.w / 2}" y="${pc.y + pc.h + 34}" text-anchor="middle" font-size="10.0" fill="${PAL.ink}">7-Day Courtyard Volume (Liters; 900 m²)</text>`;

  // Subtle bottom note unifying all 3 panels
  g += `<text x="450" y="338" text-anchor="middle" font-size="8.8" fill="${PAL.muted}">Case A (a–b): 10× <tspan font-style="italic">k</tspan><tspan dy="2" font-size="7.0">om</tspan><tspan dy="-2"> sweep (10⁻⁵ to 10⁻⁴ m (mol C m⁻²)⁻¹) · Case B (c): 35–65% mulch-shield sweep on moist (80% FC) winter soil</tspan></text>`;

  fs.writeFileSync(path.join(figDir, "fig5_site_counterfactuals.svg"), svgWrap(W, H, g));
}

// ---------------------------------------------------------------------------
// FIGURE 6: Case C — 10,000 ha Wildfire Ensemble (Dual-Band + Araucaria) & Continuous HWP Decision Curve
// Fixes Fig 9b dead-ternary label bug and elevates the 75.2% break-even into a decision graphic!
// ---------------------------------------------------------------------------
function renderFig6ReserveEnsemble() {
  const W = 900;
  const H = 378;
  const cc = cases.case_c_forest_reserve;
  const pSer = cc.baseline_passive.ensemble_series;
  const tSer = cc.intervention_buffer_thinning.ensemble_series;
  const eSer = cc.intervention_araucaria_enrichment.ensemble_series;
  const d = cc.paired_deltas;
  const be = cc.hwp_breakeven_retention_pct;

  let g = "";

  // ===== PANEL (a): Top = Dual-Band Necromass (min–max + ±95% CI); Bottom = Araucaria Live-C Share =====
  const pa = { x: 56, y: 36, w: 368, h: 176 };
  const maxN = 88;
  const sxA = (yr) => pa.x + (yr / 30) * pa.w;
  const syA = (v) => pa.y + pa.h - (v / maxN) * pa.h;
  const polyA = (pts) => pts.map(([x, y]) => `${sxA(x).toFixed(1)},${syA(y).toFixed(1)}`).join(" ");

  g += `<text x="${pa.x - 4}" y="${pa.y - 14}" font-size="11.6" font-weight="700" fill="${PAL.ink}">(a) 30-Yr Ensemble: Dead Fuel &amp; <tspan font-style="italic">Araucaria</tspan> (<tspan font-style="italic">n</tspan> = 20)</text>`;
  for (let yr = 0; yr <= 30; yr += 6) {
    const gx = sxA(yr);
    if (yr > 0) g += `<line x1="${gx.toFixed(1)}" y1="${pa.y}" x2="${gx.toFixed(1)}" y2="${pa.y + pa.h}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
  }
  for (let y = 0; y <= 80; y += 20) {
    const gy = syA(y);
    if (y > 0) g += `<line x1="${pa.x}" y1="${gy.toFixed(1)}" x2="${pa.x + pa.w}" y2="${gy.toFixed(1)}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${pa.x - 7}" y="${(gy + 3.4).toFixed(1)}" text-anchor="end" font-size="9.6" fill="${PAL.muted}">${y}</text>`;
  }
  g += openAxes(pa.x, pa.y, pa.w, pa.h);

  const minMaxBand = (ser, key, syFn) =>
    bandPolygon(
      ser.map((p) => [p.year, p[key].max]),
      ser.map((p) => [p.year, p[key].min]),
      sxA,
      syFn,
    );
  const ciBand = (ser, key, syFn) =>
    bandPolygon(
      ser.map((p) => [p.year, p[key].mean + p[key].ci95_halfwidth]),
      ser.map((p) => [p.year, Math.max(0, p[key].mean - p[key].ci95_halfwidth)]),
      sxA,
      syFn,
    );

  // Outer pale band = full 20-seed min–max spread; inner darker band = ±95% CI of mean
  g += `<polygon points="${minMaxBand(pSer, "necromass_c_mg_ha", syA)}" fill="${PAL.vermilion}" fill-opacity="0.11"/>`;
  g += `<polygon points="${minMaxBand(tSer, "necromass_c_mg_ha", syA)}" fill="${PAL.green}" fill-opacity="0.11"/>`;
  g += `<polygon points="${ciBand(pSer, "necromass_c_mg_ha", syA)}" fill="${PAL.vermilion}" fill-opacity="0.28"/>`;
  g += `<polygon points="${ciBand(tSer, "necromass_c_mg_ha", syA)}" fill="${PAL.green}" fill-opacity="0.28"/>`;
  g += `<polyline fill="none" stroke="${PAL.vermilion}" stroke-width="2.2" stroke-dasharray="5 3" points="${polyA(pSer.map((p) => [p.year, p.necromass_c_mg_ha.mean]))}"/>`;
  g += `<polyline fill="none" stroke="${PAL.green}" stroke-width="2.3" points="${polyA(tSer.map((p) => [p.year, p.necromass_c_mg_ha.mean]))}"/>`;

  // Direct end labels
  const pEnd = pSer[pSer.length - 1].necromass_c_mg_ha.mean;
  const tEnd = tSer[tSer.length - 1].necromass_c_mg_ha.mean;
  g += `<text class="halo-sm" x="${(sxA(30) - 4).toFixed(1)}" y="${(syA(pEnd) - 10).toFixed(1)}" text-anchor="end" font-size="9.0" font-weight="700" fill="${PAL.vermilion}">Passive ${fmtNum(pEnd, 1)}</text>`;
  g += `<text class="halo-sm" x="${(sxA(30) - 4).toFixed(1)}" y="${(syA(tEnd) + 20).toFixed(1)}" text-anchor="end" font-size="9.0" font-weight="700" fill="${PAL.green}">Buffer+Thin ${fmtNum(tEnd, 1)}</text>`;

  // Compact top-left shading key
  g += `<rect x="${pa.x + 8}" y="${pa.y + 6}" width="14" height="9" fill="${PAL.obs}" fill-opacity="0.28"/><text x="${pa.x + 26}" y="${pa.y + 13.5}" font-size="8.6" fill="${PAL.ink}">Inner: ±95% CI of mean</text>`;
  g += `<rect x="${pa.x + 8}" y="${pa.y + 19}" width="14" height="9" fill="${PAL.obs}" fill-opacity="0.11" stroke="${PAL.grid}" stroke-width="0.6"/><text x="${pa.x + 26}" y="${pa.y + 26.5}" font-size="8.6" fill="${PAL.muted}">Outer: 20-seed min–max spread</text>`;
  g += `<text x="16" y="${pa.y + pa.h / 2}" text-anchor="middle" font-size="9.8" fill="${PAL.ink}" transform="rotate(-90 16 ${pa.y + pa.h / 2})">Necromass (Mg C ha⁻¹)</text>`;

  // Sub-panel (a2): Araucaria Live-C Share (45–59%) sharing exact x-axis!
  const pa2 = { x: 56, y: 232, w: 368, h: 96 };
  const yMinAr = 45, yMaxAr = 59;
  const syAr = (v) => pa2.y + pa2.h - ((v - yMinAr) / (yMaxAr - yMinAr)) * pa2.h;
  const polyAr = (pts) => pts.map(([x, y]) => `${sxA(x).toFixed(1)},${syAr(y).toFixed(1)}`).join(" ");

  for (let yr = 0; yr <= 30; yr += 6) {
    const gx = sxA(yr);
    if (yr > 0) g += `<line x1="${gx.toFixed(1)}" y1="${pa2.y}" x2="${gx.toFixed(1)}" y2="${pa2.y + pa2.h}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pa2.y + pa2.h + 15}" text-anchor="middle" font-size="9.6" fill="${PAL.muted}">${yr}</text>`;
  }
  for (const yt of [46, 50, 54, 58]) {
    const gy = syAr(yt);
    g += `<line x1="${pa2.x}" y1="${gy.toFixed(1)}" x2="${pa2.x + pa2.w}" y2="${gy.toFixed(1)}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${pa2.x - 7}" y="${(gy + 3.4).toFixed(1)}" text-anchor="end" font-size="9.4" fill="${PAL.muted}">${yt}%</text>`;
  }
  g += openAxes(pa2.x, pa2.y, pa2.w, pa2.h);

  g += `<polygon points="${ciBand(eSer, "araucaria_live_c_pct", syAr)}" fill="${PAL.blue}" fill-opacity="0.24"/>`;
  g += `<polygon points="${ciBand(pSer, "araucaria_live_c_pct", syAr)}" fill="${PAL.vermilion}" fill-opacity="0.18"/>`;
  g += `<polyline fill="none" stroke="${PAL.vermilion}" stroke-width="1.8" stroke-dasharray="5 3" points="${polyAr(pSer.map((p) => [p.year, p.araucaria_live_c_pct.mean]))}"/>`;
  g += `<polyline fill="none" stroke="${PAL.green}" stroke-width="1.6" stroke-opacity="0.75" points="${polyAr(tSer.map((p) => [p.year, p.araucaria_live_c_pct.mean]))}"/>`;
  g += `<polyline fill="none" stroke="${PAL.blue}" stroke-width="2.3" points="${polyAr(eSer.map((p) => [p.year, p.araucaria_live_c_pct.mean]))}"/>`;

  const eArEnd = eSer[eSer.length - 1].araucaria_live_c_pct.mean;
  const pArEnd = pSer[pSer.length - 1].araucaria_live_c_pct.mean;
  g += `<text class="halo-sm" x="${(sxA(30) - 4).toFixed(1)}" y="${(syAr(eArEnd) - 8).toFixed(1)}" text-anchor="end" font-size="8.8" font-weight="700" fill="${PAL.blue}">Enrich ${fmtNum(eArEnd, 1)}% (+${fmtNum(d.enrichment_minus_passive_araucaria_pct.mean, 1)} pp · +${fmtInt(d.enrichment_minus_passive_araucaria_stems_ha.mean)} stems ha⁻¹)</text>`;
  g += `<text class="halo-sm" x="${(sxA(30) - 4).toFixed(1)}" y="${(syAr(pArEnd) + 14).toFixed(1)}" text-anchor="end" font-size="8.6" fill="${PAL.muted}">Passive / Thin ${fmtNum(pArEnd, 1)}%</text>`;
  g += `<text x="16" y="${pa2.y + pa2.h / 2}" text-anchor="middle" font-size="9.4" fill="${PAL.ink}" transform="rotate(-90 16 ${pa2.y + pa2.h / 2})"><tspan font-style="italic">Araucaria</tspan> (% C)</text>`;
  g += `<text x="${pa2.x + pa2.w / 2}" y="${pa2.y + pa2.h + 34}" text-anchor="middle" font-size="10.4" fill="${PAL.ink}">Simulation Year</text>`;

  // ===== PANEL (b): Top = Continuous 0–100% HWP Permanence Curve; Bottom = Physical Fuel & Fire Rail =====
  const pb = { x: 498, y: 36, w: 378, h: 176 };
  const sxH = (pct) => pb.x + (pct / 100) * pb.w;
  const yMinH = -14.0, yMaxH = 6.5;
  const syH = (v) => pb.y + pb.h - ((v - yMinH) / (yMaxH - yMinH)) * pb.h;
  const zeroYH = syH(0);

  // Exact variance reconstruction from p = 0, 0.5, 1.0 ensemble SDs
  const m0 = d.thinning_minus_passive_onsite_necb_mg_ha.mean;
  const m1 = d.thinning_minus_passive_necb_mg_ha.mean;
  const s0 = d.thinning_minus_passive_onsite_necb_mg_ha.sd;
  const s50 = d.thinning_minus_passive_system_c_hwp50_mg_ha.sd;
  const s1 = d.thinning_minus_passive_necb_mg_ha.sd;
  const tFactor = d.thinning_minus_passive_onsite_necb_mg_ha.ci95_halfwidth / s0;
  const v0 = s0 * s0;
  const v50 = s50 * s50;
  const v1 = s1 * s1;
  const varB = 2 * (v0 + v1 - 2 * v50);
  const covAB = 0.5 * (v1 - v0 - varB);
  const meanAt = (p) => m0 + p * (m1 - m0);
  const ciAt = (p) => tFactor * Math.sqrt(Math.max(0, v0 + 2 * p * covAB + p * p * varB));

  g += `<text x="${pb.x - 4}" y="${pb.y - 14}" font-size="11.6" font-weight="700" fill="${PAL.ink}">(b) System Carbon Policy Curve (Thin − Passive)</text>`;
  // Subtle win/loss policy zones
  g += `<rect x="${pb.x}" y="${pb.y}" width="${pb.w}" height="${(zeroYH - pb.y).toFixed(1)}" fill="${PAL.greenTint}" fill-opacity="0.55"/>`;
  g += `<rect x="${pb.x}" y="${zeroYH.toFixed(1)}" width="${pb.w}" height="${(pb.y + pb.h - zeroYH).toFixed(1)}" fill="${PAL.vermilionTint}" fill-opacity="0.45"/>`;
  for (const xt of [0, 25, 50, 75, 100]) {
    const gx = sxH(xt);
    if (xt > 0) g += `<line x1="${gx.toFixed(1)}" y1="${pb.y}" x2="${gx.toFixed(1)}" y2="${pb.y + pb.h}" stroke="${PAL.grid}" stroke-width="0.7"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pb.y + pb.h + 14}" text-anchor="middle" font-size="9.4" fill="${PAL.muted}">${xt}%</text>`;
  }
  for (const yt of [-12, -8, -4, 0, 4]) {
    const gy = syH(yt);
    g += `<line x1="${pb.x}" y1="${gy.toFixed(1)}" x2="${pb.x + pb.w}" y2="${gy.toFixed(1)}" stroke="${yt === 0 ? PAL.ink : PAL.grid}" stroke-width="${yt === 0 ? 1.2 : 0.7}"/>`;
    g += `<text x="${pb.x - 7}" y="${(gy + 3.4).toFixed(1)}" text-anchor="end" font-size="9.4" fill="${PAL.muted}">${fmtSigned(yt, 0)}</text>`;
  }
  g += openAxes(pb.x, pb.y, pb.w, pb.h);

  const upPts = [];
  const loPts = [];
  const midPts = [];
  for (let pct = 0; pct <= 100; pct += 5) {
    const p = pct / 100;
    const m = meanAt(p);
    const hw = ciAt(p);
    upPts.push([pct, m + hw]);
    loPts.push([pct, m - hw]);
    midPts.push([pct, m]);
  }
  g += `<polygon points="${bandPolygon(upPts, loPts, sxH, syH)}" fill="${PAL.blue}" fill-opacity="0.22"/>`;
  g += `<polyline fill="none" stroke="${PAL.blue}" stroke-width="2.4" points="${midPts.map(([x, y]) => `${sxH(x).toFixed(1)},${syH(y).toFixed(1)}`).join(" ")}"/>`;

  // Break-even 75.2% drop line & callout
  const xBe = sxH(be);
  g += `<line x1="${xBe.toFixed(1)}" y1="${zeroYH.toFixed(1)}" x2="${xBe.toFixed(1)}" y2="${pb.y + pb.h}" stroke="${PAL.ink}" stroke-dasharray="3 2" stroke-width="1.2"/>`;
  g += `<circle cx="${xBe.toFixed(1)}" cy="${zeroYH.toFixed(1)}" r="4.8" fill="${PAL.amberFill}" stroke="${PAL.ink}" stroke-width="1.4"/>`;
  g += `<text class="halo-sm" x="${(xBe - 6).toFixed(1)}" y="${(zeroYH - 10).toFixed(1)}" text-anchor="end" font-size="9.2" font-weight="700" fill="${PAL.ink}">Break-even: ${fmtNum(be, 1)}% HWP</text>`;

  // Highlight anchor dots at 0%, 50%, 100% HWP with clean non-overlapping labels!
  const anchors = [
    { pct: 0, m: m0, hw: ciAt(0), col: PAL.vermilion, dx: 8, dy: 4, anchor: "start", lbl: `0% (NECB): ${fmtNum(m0, 1)}±${fmtNum(ciAt(0), 1)}` },
    { pct: 50, m: meanAt(0.5), hw: ciAt(0.5), col: PAL.amber, dx: -8, dy: -9, anchor: "end", lbl: `50%: ${fmtNum(meanAt(0.5), 1)}±${fmtNum(ciAt(0.5), 1)}` },
    { pct: 100, m: m1, hw: ciAt(1), col: PAL.green, dx: -8, dy: -9, anchor: "end", lbl: `100%: +${fmtNum(m1, 1)}±${fmtNum(ciAt(1), 1)}` },
  ];
  for (const a of anchors) {
    g += `<circle cx="${sxH(a.pct).toFixed(1)}" cy="${syH(a.m).toFixed(1)}" r="4.2" fill="${a.col}" stroke="#ffffff" stroke-width="1.0"/>`;
    g += `<text class="halo-sm" x="${(sxH(a.pct) + a.dx).toFixed(1)}" y="${(syH(a.m) + a.dy).toFixed(1)}" text-anchor="${a.anchor}" font-size="8.6" font-weight="700" fill="${a.col}">${esc(a.lbl)}</text>`;
  }
  g += `<text x="${pb.x + 8}" y="${pb.y + 14}" font-size="8.5" font-weight="700" fill="${PAL.green}">Thinning retains more C (+)</text>`;
  g += `<text x="${(xBe - 8).toFixed(1)}" y="${pb.y + pb.h - 8}" text-anchor="end" font-size="8.5" font-weight="700" fill="${PAL.vermilion}">Passive retains more C (−)</text>`;

  g += `<text x="${pb.x + pb.w / 2}" y="${pb.y + pb.h + 29}" text-anchor="middle" font-size="9.8" fill="${PAL.ink}">Retained HWP at Year 30 (% of exported merchantable wood)</text>`;
  g += `<text x="${pb.x - 34}" y="${pb.y + pb.h / 2}" text-anchor="middle" font-size="9.6" fill="${PAL.ink}" transform="rotate(-90 ${pb.x - 34} ${pb.y + pb.h / 2})">Δ System C (Mg C ha⁻¹)</text>`;

  // Sub-panel (b2): Physical Fuel & Emission Risk Rail (shows BOTH ±95% CI AND full 20-seed min–max!)
  const pb2 = { x: 586, y: 264, w: 288, h: 64 };
  const xMinR = -9.0, xMaxR = 2.5;
  const sxR = (v) => pb2.x + ((v - xMinR) / (xMaxR - xMinR)) * pb2.w;
  g += `<text x="${pb.x - 4}" y="${pb2.y - 7}" font-size="9.6" font-weight="700" fill="${PAL.ink}">Physical Risk Deltas: Thick = ±95% CI · Thin = 20-Seed Min–Max</text>`;
  for (const xt of [-8, -6, -4, -2, 0, 2]) {
    const gx = sxR(xt);
    g += `<line x1="${gx.toFixed(1)}" y1="${pb2.y}" x2="${gx.toFixed(1)}" y2="${pb2.y + pb2.h}" stroke="${xt === 0 ? PAL.ink : PAL.grid}" stroke-width="${xt === 0 ? 1.1 : 0.7}"/>`;
    g += `<text x="${gx.toFixed(1)}" y="${pb2.y + pb2.h + 14}" text-anchor="middle" font-size="9.0" fill="${PAL.muted}">${fmtSigned(xt, 0)}</text>`;
  }
  g += `<line x1="${pb2.x}" y1="${pb2.y + pb2.h}" x2="${pb2.x + pb2.w}" y2="${pb2.y + pb2.h}" stroke="${PAL.axis}" stroke-width="0.9"/>`;

  const rails = [
    { lbl: "Dead Fuel", stat: d.thinning_minus_passive_necromass_mg_ha, col: PAL.green, note: "20/20 < 0" },
    { lbl: "Wildfire CO₂-C", stat: d.thinning_minus_passive_combusted_c_mg_ha, col: PAL.blue, note: `max ${fmtSigned(d.thinning_minus_passive_combusted_c_mg_ha.max, 1)}` },
  ];
  rails.forEach((r, i) => {
    const cy = pb2.y + 18 + i * 28;
    const m = r.stat.mean;
    const hw = r.stat.ci95_halfwidth;
    g += `<text x="${pb2.x - 8}" y="${(cy + 3.4).toFixed(1)}" text-anchor="end" font-size="9.2" font-weight="700" fill="${PAL.ink}">${esc(r.lbl)}</text>`;
    // Thin full 20-seed min–max range
    g += `<line x1="${sxR(r.stat.min).toFixed(1)}" y1="${cy.toFixed(1)}" x2="${sxR(r.stat.max).toFixed(1)}" y2="${cy.toFixed(1)}" stroke="${r.col}" stroke-width="1.3" stroke-opacity="0.7"/>`;
    g += `<line x1="${sxR(r.stat.min).toFixed(1)}" y1="${(cy - 3.5).toFixed(1)}" x2="${sxR(r.stat.min).toFixed(1)}" y2="${(cy + 3.5).toFixed(1)}" stroke="${r.col}" stroke-width="1.2"/>`;
    g += `<line x1="${sxR(r.stat.max).toFixed(1)}" y1="${(cy - 3.5).toFixed(1)}" x2="${sxR(r.stat.max).toFixed(1)}" y2="${(cy + 3.5).toFixed(1)}" stroke="${r.col}" stroke-width="1.2"/>`;
    // Thick ±95% CI bar
    g += `<line x1="${sxR(m - hw).toFixed(1)}" y1="${cy.toFixed(1)}" x2="${sxR(m + hw).toFixed(1)}" y2="${cy.toFixed(1)}" stroke="${r.col}" stroke-width="4.4" stroke-linecap="round"/>`;
    g += `<circle cx="${sxR(m).toFixed(1)}" cy="${cy.toFixed(1)}" r="3.8" fill="#ffffff" stroke="${r.col}" stroke-width="2.0"/>`;
    g += `<text class="halo-sm" x="${(sxR(m) - 2).toFixed(1)}" y="${(cy - 7.5).toFixed(1)}" text-anchor="middle" font-size="8.4" font-weight="700" fill="${r.col}">${fmtNum(m, 1)} ± ${fmtNum(hw, 1)} (${esc(r.note)})</text>`;
  });
  g += `<text x="${pb2.x + pb2.w / 2}" y="${pb2.y + pb2.h + 31}" text-anchor="middle" font-size="9.8" fill="${PAL.ink}">Paired Delta: Thinning − Passive (Mg C ha⁻¹)</text>`;

  fs.writeFileSync(path.join(figDir, "fig6_reserve_ensemble.svg"), svgWrap(W, H, g));
}

renderFig1Architecture();
renderFig2Plumber2();
renderFig3SiteDiagnostics();
renderFig4Scoreboard();
renderFig5SiteCounterfactuals();
renderFig6ReserveEnsemble();
console.log("Generated 6 pure-vector showcase SVG figures in", figDir);
