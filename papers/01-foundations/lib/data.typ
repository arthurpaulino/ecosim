// Shared live data loader & formatting helpers for Paper 1 (`papers/01-foundations/`).
// Every numerical claim in the manuscript is read directly from engine-generated JSON.

#let val = json("../build/validation.json")
#let sb = json("../build/scoreboard.json")
#let bio = json("../build/bio.json")
#let cases = json("../build/cases.json")
#let bench = json("../build/bench.json")

#let accent = rgb("#1b5436")
#let accent-soft = rgb("#eef5f0")
#let ink = rgb("#1b221e")
#let muted = rgb("#526058")
#let rule-col = rgb("#d4ddd7")

#let fmt(x, digits: 2) = {
  let factor = calc.pow(10, digits)
  let r = calc.round(x * factor) / factor
  let neg = r < 0
  let abs-r = calc.abs(r)
  let s = str(abs-r)
  let body = if digits == 0 {
    str(int(calc.round(abs-r)))
  } else if not s.contains(".") {
    s + "." + "0" * digits
  } else {
    let parts = s.split(".")
    let frac = parts.at(1)
    if frac.len() < digits {
      parts.at(0) + "." + frac + "0" * (digits - frac.len())
    } else {
      parts.at(0) + "." + frac.slice(0, digits)
    }
  }
  if neg and body != "0" and body != ("0." + "0" * digits) { "−" + body } else { body }
}

#let fmt-int(x) = {
  let n = int(calc.round(x))
  let neg = n < 0
  let s = str(calc.abs(n))
  let chars = s.clusters()
  let len = chars.len()
  let out = ""
  for (i, ch) in chars.enumerate() {
    if i > 0 and calc.rem(len - i, 3) == 0 {
      out += ","
    }
    out += ch
  }
  if neg { "−" + out } else { out }
}

// Formats a number with thousands commas and fixed decimal places, rounding before splitting
// so fractional rollover (e.g. 1957.996 -> 1,958.00) is always exact.
#let fmt-thousands(x, digits: 2) = {
  let factor = calc.pow(10, digits)
  let scaled = int(calc.round(calc.abs(x) * factor))
  let neg = x < 0 and scaled > 0
  let int-part = calc.quo(scaled, int(factor))
  let frac-part = calc.rem(scaled, int(factor))
  let int-str = fmt-int(int-part)
  let sign = if neg { "−" } else { "" }
  if digits == 0 {
    sign + int-str
  } else {
    let raw-frac = str(frac-part)
    let pad = "0" * (digits - raw-frac.len())
    sign + int-str + "." + pad + raw-frac
  }
}

#let fmt-sci(x, digits: 1) = {
  let ax = calc.abs(x)
  if ax == 0.0 {
    $0$
  } else {
    let exp0 = int(calc.floor(calc.log(ax, base: 10)))
    let mant0 = ax / calc.pow(10, exp0)
    let factor = calc.pow(10, digits)
    let rounded = calc.round(mant0 * factor) / factor
    let (mant, exp) = if rounded >= 10.0 { (rounded / 10.0, exp0 + 1) } else { (rounded, exp0) }
    let m-str = fmt(mant, digits: digits)
    let aexp = calc.abs(exp)
    if x < 0 {
      if exp < 0 { $-#m-str times 10^(-#aexp)$ } else { $-#m-str times 10^(#aexp)$ }
    } else {
      if exp < 0 { $#m-str times 10^(-#aexp)$ } else { $#m-str times 10^(#aexp)$ }
    }
  }
}

#let last-of(branch) = branch.series.at(branch.series.len() - 1)

#let find-bench(name) = bench.workloads.find(w => w.workload == name)

#let find-sb(needle) = sb.rows.find(r => r.outcome.contains(needle))

#let callout(title, body) = block(
  width: 100%,
  inset: (x: 12pt, y: 10pt),
  radius: 4pt,
  fill: accent-soft,
  stroke: (left: 2.5pt + accent, rest: 0.5pt + rule-col),
  breakable: false,
)[
  #text(weight: "bold", fill: accent, size: 9.8pt, font: "DejaVu Sans")[#title]
  #v(3pt)
  #set text(size: 9.8pt)
  #body
]
