#import "lib/data.typ": *

#set document(
  title: "EcoSim: Deterministic, Empirically Grounded Ecosystem Simulation for Restoration Planning, Forest Stewardship, and Landscape Design",
  author: "Arthur Paulino",
  date: datetime(year: 2026, month: 12, day: 26),
)

#set page(
  paper: "a4",
  margin: (top: 2.1cm, bottom: 2.1cm, left: 2.3cm, right: 2.3cm),
  header: context {
    if counter(page).get().first() > 1 {
      set text(size: 8.5pt, fill: muted, font: "DejaVu Sans")
      grid(
        columns: (1fr, auto),
        [EcoSim: Deterministic, Empirically Grounded Ecosystem Simulation],
        [Preprint · v0.1.0],
      )
      v(-4pt)
      line(length: 100%, stroke: 0.4pt + rule-col)
    }
  },
  footer: context {
    set text(size: 8.5pt, fill: muted, font: "DejaVu Sans")
    align(center)[#counter(page).display("1 / 1", both: true)]
  },
)

#set text(font: "Libertinus Serif", size: 10.5pt, fill: ink, lang: "en", costs: (widow: 100%, orphan: 100%))
#set par(justify: true, leading: 0.68em, spacing: 0.92em)
#set heading(numbering: "1.1")

#show raw.where(block: false): set text(font: "DejaVu Sans Mono", size: 0.84em)
#show heading: set par(justify: false)

#show heading.where(level: 1): it => {
  block(sticky: true, breakable: false, above: 19pt, below: 10pt)[
    #set text(font: "DejaVu Sans", size: 12.5pt, weight: "bold", fill: accent)
    #block(above: 0pt, below: 4pt)[
      #if it.numbering != none {
        counter(heading).display(it.numbering)
        h(0.45em)
      }#it.body
    ]
    #line(length: 100%, stroke: 0.6pt + rule-col)
  ]
}

#show heading.where(level: 2): it => {
  block(sticky: true, breakable: false, above: 15pt, below: 9.5pt)[
    #set text(font: "DejaVu Sans", size: 10.6pt, weight: "bold", fill: ink)
    #set par(leading: 0.45em)
    #if it.numbering != none {
      counter(heading).display(it.numbering)
      h(0.45em)
    }#it.body
  ]
}

#show heading.where(level: 3): it => {
  block(sticky: true, breakable: false, above: 12pt, below: 8.5pt)[
    #set text(font: "DejaVu Sans", size: 9.7pt, weight: "bold", fill: accent)
    #set par(leading: 0.45em)
    #if it.numbering != none {
      counter(heading).display(it.numbering)
      h(0.45em)
    }#it.body
  ]
}

#show figure: set block(above: 12pt, below: 12pt)
#show figure.where(kind: table): set figure.caption(position: top)
#show figure.caption: it => {
  set align(left)
  set text(size: 8.8pt, fill: muted)
  set par(justify: true, leading: 0.55em)
  context [
    #text(weight: "bold", fill: ink)[#it.supplement #it.counter.display(it.numbering)#it.separator]
    #it.body
  ]
}

#show table: it => {
  set text(size: 8.2pt, font: "DejaVu Sans")
  set par(justify: false, leading: 0.48em)
  it
}
#set table(
  stroke: (_, y) => if y == 0 {
    (top: 1.05pt + accent, bottom: 0.75pt + accent)
  } else {
    (bottom: 0.28pt + rule-col)
  },
  inset: (x: 5.5pt, y: 4.5pt),
  fill: (_, y) => if y == 0 { accent-soft } else if calc.odd(y) { white } else { rgb("#fafcfb") },
)

// ---------------- TITLE BLOCK ----------------
#align(center)[
  #set par(justify: false)
  #image("/frontend/godot/icon.png", width: 38pt)
  #v(6pt)
  #block(width: 96%)[
    #set par(leading: 0.46em)
    #text(font: "DejaVu Sans", size: 16.5pt, weight: "bold", fill: ink)[
      EcoSim: Deterministic, Empirically Grounded Ecosystem Simulation for Restoration Planning, Forest Stewardship, and Landscape Design
    ]
  ]
  #v(8pt)
  #text(size: 11pt, weight: "semibold")[Arthur Paulino]
  #linebreak()
  #text(size: 9.5pt, fill: muted)[
    #link("mailto:arthurleonardo.ap@gmail.com")[arthurleonardo.ap\@gmail.com] · Engine & Studio v0.1.0 · December 2026
    #linebreak()
    Open-source (MIT OR Apache-2.0): #link("https://github.com/arthurpaulino/ecosim")[github.com/arthurpaulino/ecosim]
  ]
]

#v(10pt)

#let pl_fin_abs = bio.axis_b_plumber2_22.summary_unseen_final_8.mean_et_rmse_mm_day

// ---------------- ABSTRACT (~210 words) ----------------
#block(
  width: 100%,
  inset: (x: 14pt, y: 12pt),
  radius: 5pt,
  fill: rgb("#f5f8f6"),
  stroke: 0.6pt + rule-col,
)[
  #text(font: "DejaVu Sans", size: 9.5pt, weight: "bold", fill: accent)[ABSTRACT]
  #v(4pt)
  #set text(size: 9.7pt)
  #set par(leading: 0.62em)
  Practitioners in ecological restoration, forest stewardship, and landscape design rarely have simulation tools built for interactive planning: 3D design software renders static foliage without hydrology or physiology, while research ecosystem models run in external batches and often blend physical laws with site-specific tuning. We introduce _EcoSim_ (v0.1.0), an open-source, pure-Rust terrestrial simulator that spans meter-scale plots and urban courtyards up to 10,000 ha forest reserves on ordinary desktop CPUs. EcoSim couples solar optics, wet-canopy rainfall interception, layered soil hydrology, organic-matter soil quality, plant water–energy physiology, community succession, wildfire, and management events under a deterministic scheduler enforcing per-tick carbon and water conservation below $10^(-9)$ relative tolerance (with exact 0~mg elemental nitrogen closure) and explicit _Computed_, _Calibrated_, or _Stated_ provenance tags. Offline evaluation spans Mediterranean oak drought, subtropical restoration, tropical crown competition, 22 snow-free flux towers, and a #{sb.summary.total_rows}-outcome empirical scoreboard. On the 8 strictly unseen final PLUMBER2 towers, coupled growth with wet-canopy interception achieves an evapotranspiration RMSE of #{fmt(pl_fin_abs.coupled_wet)}~mm~d⁻¹ (#{fmt(pl_fin_abs.coupled_unanchored_wet)}~mm~d⁻¹ from blind biome priors without satellite LAI), outperforming our PLUMBER1-style daily empirical ladder (`1lin`, `2lin`, and nonlinear `3km27`, #{fmt(pl_fin_abs.plumber_3km27_loso)}–#{fmt(pl_fin_abs.plumber_1lin_loso)}~mm~d⁻¹ leave-one-site-out; #{fmt(pl_fin_abs.plumber_3km27_dev)}–#{fmt(pl_fin_abs.plumber_1lin_dev)}~mm~d⁻¹ in-sample trained), while #{sb.summary.baseline_wins} scoreboard losses (dominated by site-history persistence nulls and uncalibrated transfers) pinpoint priority physics gaps for future releases. Three multi-scale counterfactual studies with explicit uncertainty brackets show how conserved branching separates durable management decisions from fragile assumptions on a cumulative, open scientific foundation.

  #v(4pt)
  #text(font: "DejaVu Sans", size: 8.6pt, fill: muted)[
    *Keywords:* ecosystem simulation~· ecological restoration~· forest stewardship~· landscape architecture~· counterfactual modeling~· mass conservation~· epistemic provenance~· empirical validation
  ]
]

#v(6pt)

#include "sections/01_introduction.typ"
#include "sections/02_method.typ"
#include "sections/03_validation.typ"
#include "sections/04_case_studies.typ"
#include "sections/05_discussion.typ"
#include "sections/06_conclusion.typ"

#pagebreak(weak: true)
#include "sections/appendix_glossary.typ"
#pagebreak(weak: true)
#include "sections/appendix_defaults.typ"

#pagebreak(weak: true)
#show regex("\b(Quercus ilex|Trema micrantha|Trema micranthum|Shorea macrophylla|Euterpe edulis|Araucaria angustifolia|Cariniana estrellensis|Bertholletia excelsa|Dipteryx odorata|Khaya grandifoliola|Lindera benzoin|Mimosa pudica|Passiflora edulis)\b"): it => emph(it)
#bibliography("/references.bib", title: "References", style: "american-psychological-association")
