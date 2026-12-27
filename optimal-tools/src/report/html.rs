use anyhow::Result;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::bench::BenchSuiteResult;
use crate::types::ComparisonResult;

pub fn write_optional(suite: &BenchSuiteResult, dir: &Path) -> Result<()> {
    let html = render(suite);
    fs::write(dir.join("latest-report.html"), html)?;
    Ok(())
}

fn render(suite: &BenchSuiteResult) -> String {
    let total = suite.comparisons.len();
    let opt_wins = suite
        .comparisons
        .iter()
        .filter(|c| c.winner == "optimized")
        .count();
    let normal_wins = suite
        .comparisons
        .iter()
        .filter(|c| c.winner == "normal")
        .count();
    let ties = suite
        .comparisons
        .iter()
        .filter(|c| c.winner == "tie")
        .count();
    let regressions = suite.comparisons.iter().filter(|c| c.regression).count();
    let correct = suite
        .comparisons
        .iter()
        .filter(|c| c.normal.correctness_ok && c.optimized.correctness_ok)
        .count();

    let finite: Vec<_> = suite
        .comparisons
        .iter()
        .filter(|c| c.speedup.is_finite() && c.speedup > 0.0)
        .collect();
    let avg_speedup = if finite.is_empty() {
        0.0
    } else {
        finite.iter().map(|c| c.speedup).sum::<f64>() / finite.len() as f64
    };
    let best = finite
        .iter()
        .max_by(|a, b| a.speedup.partial_cmp(&b.speedup).unwrap());
    let worst = finite
        .iter()
        .min_by(|a, b| a.speedup.partial_cmp(&b.speedup).unwrap());

    let mut by_cat: BTreeMap<&str, Vec<&ComparisonResult>> = BTreeMap::new();
    for c in &suite.comparisons {
        by_cat.entry(c.category.as_str()).or_default().push(c);
    }

    let dataset_mb = suite.dataset_bytes as f64 / (1024.0 * 1024.0);
    let ram_gb = suite.env.total_memory_bytes as f64 / (1024.0 * 1024.0 * 1024.0);

    let verdict = if total == 0 {
        "No comparisons in this run.".to_string()
    } else if regressions > 0 {
        format!(
            "Optimized won {opt_wins} of {total} · {regressions} regression{}",
            if regressions == 1 { "" } else { "s" }
        )
    } else {
        format!(
            "Optimized won {opt_wins} of {total} · avg {avg:.1}× faster",
            avg = avg_speedup
        )
    };

    let mut category_nav = String::from(
        r#"<button type="button" class="chip active" data-filter="all">All</button>"#,
    );
    for cat in by_cat.keys() {
        category_nav.push_str(&format!(
            r#"<button type="button" class="chip" data-filter="{f}">{label}</button>"#,
            f = html_escape(cat),
            label = humanize_category(cat),
        ));
    }

    let mut sections = String::new();
    for (cat, items) in &by_cat {
        let cat_wins = items.iter().filter(|c| c.winner == "optimized").count();
        let cat_regs = items.iter().filter(|c| c.regression).count();
        let cat_avg = {
            let fin: Vec<_> = items
                .iter()
                .filter(|c| c.speedup.is_finite() && c.speedup > 0.0)
                .collect();
            if fin.is_empty() {
                0.0
            } else {
                fin.iter().map(|c| c.speedup).sum::<f64>() / fin.len() as f64
            }
        };

        let mut rows = String::new();
        for c in items {
            rows.push_str(&comparison_row(c));
        }

        sections.push_str(&format!(
            r#"
<section class="category" data-category="{cat}">
  <header class="cat-head">
    <div>
      <h2>{title}</h2>
      <p class="cat-blurb">{blurb}</p>
    </div>
    <div class="cat-stats">
      <span><strong>{wins}</strong>/{n} optimized wins</span>
      <span>avg <strong>{avg:.1}×</strong></span>
      {reg}
    </div>
  </header>
  <div class="bench-list">{rows}</div>
</section>
"#,
            cat = html_escape(cat),
            title = humanize_category(cat),
            blurb = category_blurb(cat),
            wins = cat_wins,
            n = items.len(),
            avg = cat_avg,
            reg = if cat_regs > 0 {
                format!(
                    r#"<span class="bad">{n} regression{s}</span>"#,
                    n = cat_regs,
                    s = if cat_regs == 1 { "" } else { "s" }
                )
            } else {
                String::new()
            },
            rows = rows,
        ));
    }

    let insights = insights_html(suite, best, worst, regressions);

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width, initial-scale=1"/>
<title>KloudCode · Benchmark Report</title>
<link rel="preconnect" href="https://fonts.googleapis.com"/>
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin/>
<link href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500;600&family=Outfit:wght@400;500;600;700&display=swap" rel="stylesheet"/>
<style>
:root {{
  --ink: #12202c;
  --muted: #5a6b78;
  --line: #d7e0e7;
  --paper: #f4f7f5;
  --panel: #ffffff;
  --normal: #6d7f8f;
  --opt: #0f8a6a;
  --opt-soft: #d7f3ea;
  --warn: #b45309;
  --warn-soft: #fff1de;
  --bad: #b42318;
  --bad-soft: #fde8e6;
  --ok: #0f7a4f;
  --ok-soft: #e3f6ec;
  --shadow: 0 1px 0 rgba(18,32,44,.04), 0 12px 32px rgba(18,32,44,.06);
}}
* {{ box-sizing: border-box; }}
html {{ scroll-behavior: smooth; }}
body {{
  margin: 0;
  color: var(--ink);
  background:
    radial-gradient(1200px 500px at 10% -10%, #dff3ea 0%, transparent 55%),
    radial-gradient(900px 420px at 100% 0%, #e8eef5 0%, transparent 50%),
    var(--paper);
  font-family: "Outfit", system-ui, sans-serif;
  line-height: 1.45;
}}
.wrap {{ max-width: 1080px; margin: 0 auto; padding: 2rem 1.25rem 4rem; }}
.brand {{
  display: flex; flex-wrap: wrap; align-items: end; justify-content: space-between;
  gap: 1rem; margin-bottom: 1.5rem;
}}
.brand-mark {{
  font-size: clamp(2rem, 4vw, 2.75rem);
  font-weight: 700; letter-spacing: -0.04em; line-height: 1;
}}
.brand-mark span {{ color: var(--opt); }}
.brand-sub {{ color: var(--muted); margin: 0.35rem 0 0; max-width: 34rem; }}
.stamp {{
  font-family: "IBM Plex Mono", monospace;
  font-size: 0.78rem; color: var(--muted);
  text-align: right;
}}
.verdict {{
  background: linear-gradient(135deg, #103528 0%, #0f8a6a 58%, #2bb38a 100%);
  color: #f3fffa;
  border-radius: 18px;
  padding: 1.25rem 1.4rem;
  box-shadow: var(--shadow);
  margin-bottom: 1.25rem;
}}
.verdict-kicker {{
  font-family: "IBM Plex Mono", monospace;
  font-size: 0.72rem; letter-spacing: 0.08em; text-transform: uppercase;
  opacity: 0.8; margin: 0 0 0.35rem;
}}
.verdict h1 {{
  margin: 0; font-size: clamp(1.35rem, 3vw, 1.85rem);
  font-weight: 650; letter-spacing: -0.02em;
}}
.verdict p {{ margin: 0.45rem 0 0; opacity: 0.9; max-width: 42rem; }}
.kpis {{
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
  gap: 0.75rem;
  margin-bottom: 1.5rem;
}}
.kpi {{
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 14px;
  padding: 0.9rem 1rem;
  box-shadow: var(--shadow);
}}
.kpi .label {{
  font-family: "IBM Plex Mono", monospace;
  font-size: 0.7rem; letter-spacing: 0.06em;
  text-transform: uppercase; color: var(--muted);
}}
.kpi .value {{
  font-size: 1.55rem; font-weight: 700; letter-spacing: -0.03em;
  margin-top: 0.2rem;
}}
.kpi .hint {{ font-size: 0.82rem; color: var(--muted); margin-top: 0.15rem; }}
.kpi.warn .value {{ color: var(--warn); }}
.kpi.bad .value {{ color: var(--bad); }}
.kpi.good .value {{ color: var(--ok); }}

.howto {{
  display: grid; gap: 0.75rem;
  grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
  margin-bottom: 1.75rem;
}}
.howto article {{
  border-left: 3px solid var(--opt);
  padding: 0.15rem 0 0.15rem 0.85rem;
}}
.howto h3 {{ margin: 0; font-size: 0.95rem; }}
.howto p {{ margin: 0.25rem 0 0; color: var(--muted); font-size: 0.9rem; }}

.legend {{
  display: flex; flex-wrap: wrap; gap: 1rem; align-items: center;
  margin: 0 0 1rem; color: var(--muted); font-size: 0.88rem;
}}
.swatch {{
  display: inline-block; width: 14px; height: 8px; border-radius: 999px;
  vertical-align: middle; margin-right: 0.35rem;
}}
.swatch.n {{ background: var(--normal); }}
.swatch.o {{ background: var(--opt); }}

.filters {{
  display: flex; flex-wrap: wrap; gap: 0.45rem;
  margin-bottom: 1.25rem; position: sticky; top: 0; z-index: 5;
  padding: 0.65rem 0; background: color-mix(in srgb, var(--paper) 88%, transparent);
  backdrop-filter: blur(8px);
}}
.chip {{
  border: 1px solid var(--line);
  background: var(--panel);
  color: var(--ink);
  border-radius: 999px;
  padding: 0.4rem 0.85rem;
  font: inherit; font-size: 0.86rem; font-weight: 500;
  cursor: pointer;
}}
.chip:hover {{ border-color: #9db0bd; }}
.chip.active {{
  background: var(--ink); color: #fff; border-color: var(--ink);
}}

.category {{ margin-bottom: 1.75rem; }}
.category[hidden] {{ display: none; }}
.cat-head {{
  display: flex; flex-wrap: wrap; justify-content: space-between; gap: 0.75rem;
  align-items: end; margin-bottom: 0.75rem;
}}
.cat-head h2 {{
  margin: 0; font-size: 1.35rem; letter-spacing: -0.02em;
}}
.cat-blurb {{ margin: 0.2rem 0 0; color: var(--muted); font-size: 0.92rem; }}
.cat-stats {{
  display: flex; flex-wrap: wrap; gap: 0.75rem;
  font-family: "IBM Plex Mono", monospace; font-size: 0.78rem; color: var(--muted);
}}
.cat-stats .bad {{ color: var(--bad); }}

.bench {{
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 14px;
  padding: 0.95rem 1rem;
  margin-bottom: 0.55rem;
  box-shadow: var(--shadow);
}}
.bench-top {{
  display: grid;
  grid-template-columns: minmax(0, 1.2fr) minmax(180px, 1.6fr) auto;
  gap: 0.85rem; align-items: center;
}}
@media (max-width: 820px) {{
  .bench-top {{ grid-template-columns: 1fr; }}
}}
.bench-name {{
  font-weight: 600; letter-spacing: -0.01em;
}}
.bench-id {{
  font-family: "IBM Plex Mono", monospace;
  font-size: 0.72rem; color: var(--muted); margin-top: 0.15rem;
}}
.meta-line {{
  display: flex; flex-wrap: wrap; gap: 0.45rem; margin-top: 0.4rem;
}}
.pill {{
  font-family: "IBM Plex Mono", monospace;
  font-size: 0.7rem;
  border-radius: 999px;
  padding: 0.18rem 0.5rem;
  background: #eef3f6; color: var(--muted);
}}
.pill.ok {{ background: var(--ok-soft); color: var(--ok); }}
.pill.fail {{ background: var(--bad-soft); color: var(--bad); }}

.bars {{ display: grid; gap: 0.35rem; }}
.bar-row {{
  display: grid; grid-template-columns: 72px 1fr auto;
  gap: 0.5rem; align-items: center;
  font-size: 0.78rem;
}}
.bar-row .who {{ color: var(--muted); font-family: "IBM Plex Mono", monospace; }}
.track {{
  height: 10px; background: #e8eef3; border-radius: 999px; overflow: hidden;
}}
.fill {{ height: 100%; border-radius: 999px; }}
.fill.n {{ background: var(--normal); }}
.fill.o {{ background: var(--opt); }}
.bar-row .ms {{
  font-family: "IBM Plex Mono", monospace;
  min-width: 4.5rem; text-align: right; font-variant-numeric: tabular-nums;
}}

.badge {{
  font-family: "IBM Plex Mono", monospace;
  font-weight: 600; font-size: 0.9rem;
  border-radius: 12px; padding: 0.55rem 0.7rem;
  text-align: center; min-width: 5.5rem;
}}
.badge.win {{ background: var(--opt-soft); color: var(--opt); }}
.badge.flat {{ background: #eef3f6; color: var(--muted); }}
.badge.lose {{ background: var(--bad-soft); color: var(--bad); }}
.badge .sub {{
  display: block; font-weight: 500; font-size: 0.68rem;
  margin-top: 0.15rem; opacity: 0.85;
}}

details.more {{ margin-top: 0.7rem; }}
details.more summary {{
  cursor: pointer; color: var(--muted); font-size: 0.84rem;
  list-style: none;
}}
details.more summary::-webkit-details-marker {{ display: none; }}
details.more summary::before {{ content: "▸ "; }}
details.more[open] summary::before {{ content: "▾ "; }}
.grid-metrics {{
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
  gap: 0.55rem; margin-top: 0.65rem;
}}
.metric {{
  background: #f7fafb; border-radius: 10px; padding: 0.55rem 0.65rem;
}}
.metric .k {{
  font-family: "IBM Plex Mono", monospace;
  font-size: 0.68rem; color: var(--muted); text-transform: uppercase;
  letter-spacing: 0.04em;
}}
.metric .v {{ font-weight: 600; margin-top: 0.1rem; font-variant-numeric: tabular-nums; }}
.notes {{
  margin: 0.55rem 0 0; padding-left: 1.1rem; color: var(--muted); font-size: 0.84rem;
}}

.insights {{
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 16px;
  padding: 1.15rem 1.25rem;
  box-shadow: var(--shadow);
  margin: 2rem 0 1.25rem;
}}
.insights h2 {{ margin: 0 0 0.75rem; letter-spacing: -0.02em; }}
.insights ul {{ margin: 0; padding-left: 1.15rem; }}
.insights li {{ margin: 0.35rem 0; }}
.insights .tag {{
  font-family: "IBM Plex Mono", monospace; font-size: 0.75rem;
  background: var(--opt-soft); color: var(--opt);
  border-radius: 6px; padding: 0.1rem 0.35rem;
}}
.insights .tag.warn {{ background: var(--warn-soft); color: var(--warn); }}
.insights .tag.bad {{ background: var(--bad-soft); color: var(--bad); }}

.footer {{
  margin-top: 1.5rem; padding-top: 1rem; border-top: 1px solid var(--line);
  color: var(--muted); font-size: 0.86rem;
}}
.footer dl {{
  display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  gap: 0.55rem 1rem; margin: 0.75rem 0 0;
}}
.footer dt {{
  font-family: "IBM Plex Mono", monospace; font-size: 0.7rem;
  text-transform: uppercase; letter-spacing: 0.05em;
}}
.footer dd {{ margin: 0.1rem 0 0; color: var(--ink); font-weight: 500; }}
.empty {{
  text-align: center; color: var(--muted); padding: 2rem; display: none;
}}
</style>
</head>
<body>
<main class="wrap">
  <header class="brand">
    <div>
      <div class="brand-mark">Kloud<span>Code</span></div>
      <p class="brand-sub">Performance Benchmark Lab — Normal (sequential) vs Optimized (parallel, cached, incremental) on the same dataset.</p>
    </div>
    <div class="stamp">
      profile <strong>{profile}</strong><br/>
      {files} files · {dataset_mb:.1} MB<br/>
      {ts}
    </div>
  </header>

  <section class="verdict" aria-label="Run verdict">
    <p class="verdict-kicker">Measured on your machine · nothing fabricated</p>
    <h1>{verdict}</h1>
    <p>Bars are relative wall time within each row (shorter = faster). Speedup = Normal time ÷ Optimized time. Values above 1× mean Optimized is faster.</p>
  </section>

  <section class="kpis" aria-label="Key numbers">
    <div class="kpi good">
      <div class="label">Optimized wins</div>
      <div class="value">{opt_wins}/{total}</div>
      <div class="hint">{ties} tie · {normal_wins} normal</div>
    </div>
    <div class="kpi">
      <div class="label">Avg speedup</div>
      <div class="value">{avg_speedup:.1}×</div>
      <div class="hint">across finite results</div>
    </div>
    <div class="kpi {best_class}">
      <div class="label">Biggest win</div>
      <div class="value">{best_speedup}</div>
      <div class="hint">{best_name}</div>
    </div>
    <div class="kpi {reg_class}">
      <div class="label">Regressions</div>
      <div class="value">{regressions}</div>
      <div class="hint">&gt;5% slower than Normal</div>
    </div>
    <div class="kpi {ok_class}">
      <div class="label">Correctness</div>
      <div class="value">{correct}/{total}</div>
      <div class="hint">engines agree on outputs</div>
    </div>
  </section>

  <section class="howto" aria-label="How to read">
    <article>
      <h3>1. Start with the verdict</h3>
      <p>One sentence tells you if Optimized is ahead overall and whether any benches regressed.</p>
    </article>
    <article>
      <h3>2. Filter by category</h3>
      <p>Jump to search, hashing, indexing, editing, or concurrency without scrolling the whole table.</p>
    </article>
    <article>
      <h3>3. Compare the bars</h3>
      <p>Gray = Normal, teal = Optimized. Open “Details” for P50/P95, CPU, and peak RAM.</p>
    </article>
  </section>

  <div class="legend">
    <span><span class="swatch n"></span>Normal (baseline)</span>
    <span><span class="swatch o"></span>Optimized</span>
    <span>warmup {warmup} · measured {runs} · workers {workers}</span>
  </div>

  <nav class="filters" aria-label="Filter by category">{category_nav}</nav>
  <p class="empty" id="empty-msg">No benchmarks in this category.</p>

  {sections}

  {insights}

  <footer class="footer">
    <strong>Environment</strong>
    <dl>
      <div><dt>OS / Arch</dt><dd>{os} · {arch}</dd></div>
      <div><dt>CPU / RAM</dt><dd>{cores} cores · {ram_gb:.1} GB</dd></div>
      <div><dt>Rustc</dt><dd>{rustc}</dd></div>
      <div><dt>Suite wall</dt><dd>{wall:.1}s (startup {startup} ms)</dd></div>
      <div><dt>Host</dt><dd>{host}</dd></div>
      <div><dt>Seed</dt><dd>{seed}</dd></div>
    </dl>
    <p style="margin-top:1rem">Regenerate with <code>cargo run --release -- report</code>. Raw data: <code>latest-summary.json</code>.</p>
  </footer>
</main>
<script>
(function () {{
  const chips = document.querySelectorAll('.chip');
  const sections = document.querySelectorAll('.category');
  const empty = document.getElementById('empty-msg');
  chips.forEach(chip => {{
    chip.addEventListener('click', () => {{
      chips.forEach(c => c.classList.remove('active'));
      chip.classList.add('active');
      const f = chip.dataset.filter;
      let shown = 0;
      sections.forEach(sec => {{
        const show = f === 'all' || sec.dataset.category === f;
        sec.hidden = !show;
        if (show) shown++;
      }});
      empty.style.display = shown ? 'none' : 'block';
    }});
  }});
}})();
</script>
</body>
</html>
"##,
        profile = html_escape(&suite.profile),
        files = suite.dataset_files,
        dataset_mb = dataset_mb,
        ts = html_escape(&short_ts(&suite.env.timestamp)),
        verdict = html_escape(&verdict),
        opt_wins = opt_wins,
        total = total,
        ties = ties,
        normal_wins = normal_wins,
        avg_speedup = avg_speedup,
        best_class = if best.map(|c| c.speedup >= 2.0).unwrap_or(false) {
            "good"
        } else {
            ""
        },
        best_speedup = best
            .map(|c| format!("{:.1}×", c.speedup))
            .unwrap_or_else(|| "—".into()),
        best_name = best
            .map(|c| humanize_bench(&c.name))
            .unwrap_or_else(|| "n/a".into()),
        reg_class = if regressions > 0 { "bad" } else { "good" },
        regressions = regressions,
        ok_class = if correct == total && total > 0 {
            "good"
        } else if correct < total {
            "warn"
        } else {
            ""
        },
        correct = correct,
        warmup = suite.config.warmup_runs,
        runs = suite.config.measured_runs,
        workers = suite.config.max_workers,
        category_nav = category_nav,
        sections = sections,
        insights = insights,
        os = html_escape(&suite.env.os),
        arch = html_escape(&suite.env.arch),
        cores = suite.env.cpu_cores,
        ram_gb = ram_gb,
        rustc = html_escape(&suite.env.rustc_version),
        wall = suite.total_wall_secs,
        startup = suite.startup_ms,
        host = html_escape(&suite.env.hostname),
        seed = format!("{:#x}", suite.config.seed),
    )
}

fn comparison_row(c: &ComparisonResult) -> String {
    let n = c.normal.wall_time_ns as f64;
    let o = c.optimized.wall_time_ns as f64;
    let max = n.max(o).max(1.0);
    let nw = (n / max) * 100.0;
    let ow = (o / max) * 100.0;

    let (badge_class, badge_label, badge_sub) = if c.regression {
        (
            "lose",
            format!("{:.2}×", c.speedup),
            "regression".to_string(),
        )
    } else if c.winner == "tie" || (c.speedup - 1.0).abs() < 0.05 {
        ("flat", format!("{:.2}×", c.speedup), "≈ same".to_string())
    } else if c.speedup >= 1.0 {
        (
            "win",
            format!("{:.2}×", c.speedup),
            format!("{:.0}% less time", c.time_reduction_pct),
        )
    } else {
        (
            "lose",
            format!("{:.2}×", c.speedup),
            "Normal faster".to_string(),
        )
    };

    let ok = c.normal.correctness_ok && c.optimized.correctness_ok;
    let ok_pill = if ok {
        r#"<span class="pill ok">correct</span>"#
    } else {
        r#"<span class="pill fail">mismatch</span>"#
    };

    let mut notes = Vec::new();
    notes.extend(c.normal.notes.iter().cloned());
    notes.extend(c.optimized.notes.iter().cloned());
    notes.sort();
    notes.dedup();
    let notes_html = if notes.is_empty() {
        String::new()
    } else {
        format!(
            "<ul class='notes'>{}</ul>",
            notes
                .iter()
                .map(|n| format!("<li>{}</li>", html_escape(n)))
                .collect::<Vec<_>>()
                .join("")
        )
    };

    format!(
        r#"
<article class="bench">
  <div class="bench-top">
    <div>
      <div class="bench-name">{title}</div>
      <div class="bench-id">{id}</div>
      <div class="meta-line">
        {ok_pill}
        <span class="pill">winner: {winner}</span>
      </div>
    </div>
    <div class="bars" title="Relative wall time">
      <div class="bar-row">
        <span class="who">Normal</span>
        <div class="track"><div class="fill n" style="width:{nw:.1}%"></div></div>
        <span class="ms">{n_ms}</span>
      </div>
      <div class="bar-row">
        <span class="who">Optim.</span>
        <div class="track"><div class="fill o" style="width:{ow:.1}%"></div></div>
        <span class="ms">{o_ms}</span>
      </div>
    </div>
    <div class="badge {badge_class}">{badge_label}<span class="sub">{badge_sub}</span></div>
  </div>
  <details class="more">
    <summary>Details — latency, throughput, resources</summary>
    <div class="grid-metrics">
      <div class="metric"><div class="k">Normal P50</div><div class="v">{n_p50}</div></div>
      <div class="metric"><div class="k">Optim. P50</div><div class="v">{o_p50}</div></div>
      <div class="metric"><div class="k">Normal P95</div><div class="v">{n_p95}</div></div>
      <div class="metric"><div class="k">Optim. P95</div><div class="v">{o_p95}</div></div>
      <div class="metric"><div class="k">Normal MB/s</div><div class="v">{n_mbs:.1}</div></div>
      <div class="metric"><div class="k">Optim. MB/s</div><div class="v">{o_mbs:.1}</div></div>
      <div class="metric"><div class="k">Normal peak RAM</div><div class="v">{n_ram}</div></div>
      <div class="metric"><div class="k">Optim. peak RAM</div><div class="v">{o_ram}</div></div>
      <div class="metric"><div class="k">Normal CPU</div><div class="v">{n_cpu:.0}%</div></div>
      <div class="metric"><div class="k">Optim. CPU</div><div class="v">{o_cpu:.0}%</div></div>
      <div class="metric"><div class="k">Throughput Δ</div><div class="v">{tp:+.0}%</div></div>
      <div class="metric"><div class="k">Samples</div><div class="v">{samples}</div></div>
    </div>
    {notes}
  </details>
</article>
"#,
        title = html_escape(&humanize_bench(&c.name)),
        id = html_escape(&c.name),
        ok_pill = ok_pill,
        winner = html_escape(&c.winner),
        nw = nw,
        ow = ow,
        n_ms = format_ns(c.normal.wall_time_ns),
        o_ms = format_ns(c.optimized.wall_time_ns),
        badge_class = badge_class,
        badge_label = badge_label,
        badge_sub = badge_sub,
        n_p50 = format_ns(c.normal.latency.median_ns),
        o_p50 = format_ns(c.optimized.latency.median_ns),
        n_p95 = format_ns(c.normal.latency.p95_ns),
        o_p95 = format_ns(c.optimized.latency.p95_ns),
        n_mbs = c.normal.mb_per_sec,
        o_mbs = c.optimized.mb_per_sec,
        n_ram = format_bytes(c.normal.peak_ram_bytes),
        o_ram = format_bytes(c.optimized.peak_ram_bytes),
        n_cpu = c.normal.cpu_percent,
        o_cpu = c.optimized.cpu_percent,
        tp = c.throughput_improvement_pct,
        samples = c.normal.latency.samples.max(c.optimized.latency.samples),
        notes = notes_html,
    )
}

fn insights_html(
    suite: &BenchSuiteResult,
    best: Option<&&ComparisonResult>,
    worst: Option<&&ComparisonResult>,
    regressions: usize,
) -> String {
    let mut items = Vec::new();

    if let Some(b) = best {
        items.push(format!(
            r#"<li><span class="tag">best</span> <strong>{}</strong> — Optimized is <strong>{:.1}×</strong> faster ({:.0}% less wall time).</li>"#,
            html_escape(&humanize_bench(&b.name)),
            b.speedup,
            b.time_reduction_pct
        ));
    }

    let flat: Vec<_> = suite
        .comparisons
        .iter()
        .filter(|c| c.speedup < 1.1 && !c.regression)
        .take(4)
        .collect();
    if !flat.is_empty() {
        let names = flat
            .iter()
            .map(|c| humanize_bench(&c.name))
            .collect::<Vec<_>>()
            .join(", ");
        items.push(format!(
            r#"<li><span class="tag warn">flat</span> Little gain on: {}.</li>"#,
            html_escape(&names)
        ));
    }

    if regressions > 0 {
        let regs: Vec<_> = suite.comparisons.iter().filter(|c| c.regression).collect();
        let names = regs
            .iter()
            .map(|c| format!("{} ({:.2}×)", humanize_bench(&c.name), c.speedup))
            .collect::<Vec<_>>()
            .join(", ");
        items.push(format!(
            r#"<li><span class="tag bad">watch</span> Regressions (&gt;5% slower): {}.</li>"#,
            html_escape(&names)
        ));
    } else if let Some(w) = worst {
        if w.speedup < 1.2 {
            items.push(format!(
                r#"<li><span class="tag warn">smallest gain</span> <strong>{}</strong> at {:.2}× — worth checking under heavier profiles.</li>"#,
                html_escape(&humanize_bench(&w.name)),
                w.speedup
            ));
        }
    }

    items.push(
        r#"<li><span class="tag">tip</span> More workers are not always faster on 16&nbsp;GB laptops — concurrency benches often plateau.</li>"#.into(),
    );
    items.push(
        r#"<li><span class="tag">tip</span> Prefer BLAKE3/XXH3 when cryptographic hashing is not required; keep incremental indexing for edit-heavy flows.</li>"#.into(),
    );

    format!(
        r#"
<section class="insights">
  <h2>What this means</h2>
  <ul>{}</ul>
</section>
"#,
        items.join("\n")
    )
}

fn humanize_bench(name: &str) -> String {
    let pretty = name.replace('_', " ");
    let mut chars = pretty.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

fn humanize_category(cat: &str) -> String {
    match cat {
        "discovery" => "Discovery".into(),
        "search" => "Search".into(),
        "hashing" => "Hashing".into(),
        "indexing" => "Indexing".into(),
        "intelligence" => "Intelligence".into(),
        "cache" => "Cache".into(),
        "editing" => "Editing".into(),
        "context" => "Context".into(),
        "concurrency" => "Concurrency".into(),
        other => humanize_bench(other),
    }
}

fn category_blurb(cat: &str) -> &'static str {
    match cat {
        "discovery" => "How fast each engine finds files in the repo tree.",
        "search" => "Text and regex search across the dataset.",
        "hashing" => "Content hashing throughput (SHA-256 / BLAKE3 / XXH3).",
        "indexing" => "Full index build, warm load, and incremental updates.",
        "intelligence" => "Symbol parse and lookup (syntactic, not LSP-grade).",
        "cache" => "Cold vs warm repeated queries with engine caches.",
        "editing" => "Safe multi-file edits with conflict checks.",
        "context" => "Building context bundles for downstream work.",
        "concurrency" => "Simulated agents working in parallel.",
        _ => "Category results for this run.",
    }
}

fn format_ns(ns: u64) -> String {
    let d = std::time::Duration::from_nanos(ns);
    if d.as_secs() >= 1 {
        format!("{:.2}s", d.as_secs_f64())
    } else if d.as_millis() >= 1 {
        format!("{:.1}ms", d.as_secs_f64() * 1000.0)
    } else {
        format!("{:.0}µs", d.as_secs_f64() * 1_000_000.0)
    }
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn short_ts(ts: &str) -> String {
    // Keep date + time if ISO-like; otherwise pass through.
    if let Some((date, rest)) = ts.split_once('T') {
        let time = rest.get(..8).unwrap_or(rest);
        format!("{date} {time} UTC")
    } else {
        ts.to_string()
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
