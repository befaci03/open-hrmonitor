import { api } from "./api.js";
import { chartReader, drawChart, nearest, pointsOf, spanOf, roundTimes, timeOf, zoneShare } from "./chart.js";
import { confirmAction, guarded, h, toast } from "./dom.js";
import { locale, plural, t } from "./i18n.js";

const COLORS = ["--pen", "--focus", "--good", "--warn"];
/** Shorter ones are mostly somebody trying on the watch. */
const MIN_SESSION_MS = 60_000;

/** Sessions picked for the comparison. Kept while the dashboard is open. */
let picked = [];

const keyOf = ({ device_id: device, from }) => `${device}-${from}`;
const measured = (summary) => summary.zones_ms.reduce((sum, ms) => sum + ms, 0);
const round = (value) => (value === null || value === undefined ? "--" : Math.round(value));
const longDate = (date) => date.toLocaleDateString(locale, { weekday: "long", day: "numeric", month: "long", year: "numeric" });
const shortDate = (ts) => new Date(ts).toLocaleDateString(locale, { day: "numeric", month: "short" });
const isoOf = (date) => [date.getFullYear(), date.getMonth() + 1, date.getDate()].map((part) => String(part).padStart(2, "0")).join("-");
/** Days are counted with the calendar, because not all of them have 24 hours. */
const plusDays = (date, days) => new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);

function dateFrom(text) {
  const [, year, month, day] = /^(\d{4})-(\d\d)-(\d\d)$/.exec(text ?? "")?.map(Number) ?? [];
  const date = new Date(year, month - 1, day);
  return year && date <= new Date() ? date : null;
}

export function dataPage(main, context, [asked], signal) {
  let day = dateFrom(asked) ?? plusDays(new Date(), 0);
  let month = new Date(day.getFullYear(), day.getMonth(), 1);
  let sessions = [];
  const { settings } = context;

  const title = h("h2", { "aria-live": "polite" });
  const previous = h("button", { type: "button", class: "button button-small", "aria-label": t("Previous month"), onclick: () => turn(-1) }, "‹");
  const next = h("button", { type: "button", class: "button button-small", "aria-label": t("Next month"), onclick: () => turn(1) }, "›");
  const total = h("dl", { class: "stats" });
  const calendar = h("div", { class: "calendar" });
  const note = h("p", { class: "hint" });
  const dayTitle = h("h2");
  const dayStats = h("dl", { class: "stats" });
  const dayZones = h("div", { class: "zone-share" });
  const list = h("ul", { class: "sessions" });
  const nothing = h("p", { class: "intro", hidden: true }, t("Nothing was measured on this day."));
  const dayChart = chart();
  const duel = h("section", { class: "data-compare" });

  main.append(
    h("h1", {}, t("Data")),
    h(
      "section",
      { class: "data-month" },
      h("div", { class: "month-head" }, h("div", { class: "row" }, previous, next, title), total),
      calendar,
      note,
    ),
    h("section", { class: "data-day" }, dayTitle, nothing, dayStats, dayChart.element, dayZones, list),
    duel,
  );

  function turn(by) {
    month = new Date(month.getFullYear(), month.getMonth() + by, 1);
    showMonth();
  }

  const showMonth = guarded(async () => {
    const asked = month;
    const today = plusDays(new Date(), 0);
    title.textContent = month.toLocaleDateString(locale, { month: "long", year: "numeric" });
    next.disabled = new Date(month.getFullYear(), month.getMonth() + 1, 1) > today;
    const count = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate();
    const starts = Array.from({ length: count + 1 }, (_, index) => plusDays(month, index).getTime());
    const days = await api.get(`/days?starts=${starts.join()}`);
    if (signal.aborted || asked !== month) return;

    const used = days.filter((one) => one.readings);
    const low = Math.min(...used.map((one) => one.min)) - 5;
    const high = Math.max(...used.map((one) => one.max)) + 5;
    const names = [t("Mon"), t("Tue"), t("Wed"), t("Thu"), t("Fri"), t("Sat"), t("Sun")];
    if (settings.week_starts_sunday) names.unshift(names.pop());
    const offset = (month.getDay() + (settings.week_starts_sunday ? 0 : 6)) % 7;
    calendar.replaceChildren(
      ...names.map((name) => h("span", { class: "calendar-name" }, name)),
      ...days.map((one, index) => cell(plusDays(month, index), one, { low, high, today })),
    );
    calendar.children[7].style.gridColumnStart = offset + 1;
    markDay();

    const readings = used.reduce((sum, one) => sum + one.readings, 0);
    total.replaceChildren(...stats(used.length ? [
      [t("Lowest"), Math.min(...used.map((one) => one.min))],
      [t("Average"), Math.round(used.reduce((sum, one) => sum + one.avg * one.readings, 0) / readings)],
      [t("Highest"), Math.max(...used.map((one) => one.max))],
      [t("Measured"), spanOf(used.reduce((sum, one) => sum + measured(one), 0))],
    ] : []));
    const keeps = settings.retention_days;
    const isCut = keeps > 0 && month < plusDays(today, -keeps);
    note.replaceChildren(...(isCut ? [plural(keeps, "Readings are deleted after {0} day.", "Readings are deleted after {0} days."), " ", h("a", { href: "#/settings" }, t("Keep them longer"))] : []));
  });

  /** A day with the range of its heart rate, on the same scale as the rest of the month. */
  function cell(date, summary, { low, high, today }) {
    const iso = isoOf(date);
    const has = summary.readings > 0;
    const range = h("span", { class: "day-range" });
    if (has) {
      const place = (bpm) => ((bpm - low) / (high - low)) * 100;
      range.style.bottom = `${place(summary.min)}%`;
      range.style.top = `${100 - place(summary.max)}%`;
      const middle = h("span", { class: "day-average" });
      middle.style.bottom = `${((summary.avg - summary.min) / Math.max(1, summary.max - summary.min)) * 100}%`;
      range.append(middle);
    }
    const spoken = has ? t`average ${round(summary.avg)}, from ${summary.min} to ${summary.max} BPM` : t("nothing measured");
    return h(
      "button",
      {
        type: "button",
        class: `day ${has ? "" : "is-empty"} ${+date === +today ? "is-today" : ""}`,
        dataset: { day: iso },
        disabled: date > today,
        "aria-label": `${longDate(date)}: ${spoken}`,
        onclick: () => pickDay(date),
      },
      h("span", { class: "day-number" }, date.getDate()),
      has && h("span", { class: "day-scale" }, range),
      has && h("span", { class: "day-text" }, h("b", {}, round(summary.avg)), h("small", {}, t`${summary.min} to ${summary.max}`)),
    );
  }

  function markDay() {
    for (const one of calendar.querySelectorAll(".day")) one.setAttribute("aria-pressed", String(one.dataset.day === isoOf(day)));
  }

  function pickDay(date) {
    day = date;
    // Stays in the address for a reload, without going through the whole page again.
    history.replaceState(null, "", `#/data/${isoOf(day)}`);
    markDay();
    showDay();
  }

  const showDay = guarded(async () => {
    const asked = day;
    const [from, to] = [day.getTime(), plusDays(day, 1).getTime()];
    dayTitle.textContent = longDate(day);
    const [found, [summary]] = await Promise.all([api.get(`/measurements?from=${from}&to=${to}`), api.get(`/days?starts=${from},${to}`)]);
    if (signal.aborted || asked !== day) return;
    sessions = found.filter((one) => one.to - one.from >= MIN_SESSION_MS);

    const has = summary.readings > 0;
    nothing.hidden = has;
    dayChart.element.hidden = !has;
    dayStats.replaceChildren(...stats(has ? [[t("Lowest"), summary.min], [t("Average"), round(summary.avg)], [t("Highest"), summary.max], [t("Measured"), spanOf(measured(summary))]] : []));
    dayZones.replaceChildren(...zoneShare(summary.zones_ms, settings.zones, (ms) => spanOf(ms)));
    paintSessions();
    if (!has) return;

    // Only as much of the day as there is something to see, with a little room.
    const first = Math.min(...found.map((one) => one.from), to);
    const last = Math.min(Math.max(...found.map((one) => one.to), from), to);
    const room = Math.max(300_000, (last - first) * 0.08);
    const start = Math.max(from, found.length ? first - room : from);
    const end = Math.min(to, found.length ? last + room : to);
    const result = await api.get(`/history?from=${start}&to=${end}`);
    if (signal.aborted || asked !== day) return;
    dayChart.show({ series: [{ points: pointsOf(result) }], from: start, to: end, isClock: true, label: (ts) => timeOf(ts, settings) });
  });

  function paintSessions() {
    list.replaceChildren(...sessions.map((session) => {
      const key = keyOf(session);
      const isPicked = picked.some((one) => keyOf(one) === key);
      const compare = h("button", {
        type: "button",
        class: "button button-small",
        "aria-pressed": String(isPicked),
        onclick: () => {
          if (isPicked) picked = picked.filter((one) => keyOf(one) !== key);
          else if (picked.length === COLORS.length) return toast(t`You can compare up to ${COLORS.length} sessions.`, "error");
          else picked = [...picked, session];
          paintSessions();
          showDuel();
        },
      }, isPicked ? t("Comparing") : t("Compare"));
      const query = `device_id=${session.device_id}&from=${session.from}&to=${session.to}`;
      return h(
        "li",
        {},
        h("strong", {}, t`${timeOf(session.from, settings)} to ${timeOf(session.to, settings)}`),
        h("span", {}, spanOf(session.to - session.from)),
        h("span", {}, t`${session.min} to ${session.max} BPM, average ${round(session.avg)}`),
        h("span", { class: "session-device" }, context.deviceName(session.device_id)),
        h(
          "span",
          { class: "row" },
          compare,
          h("a", { class: "button button-small", href: `/api/export.csv?${query}`, download: "", "aria-label": t`Download the session of ${timeOf(session.from, settings)} as CSV` }, "CSV"),
          h("button", { type: "button", class: "button button-small button-quiet", onclick: () => remove(session, query) }, t("Delete")),
        ),
      );
    }));
  }

  const remove = guarded(async (session, query) => {
    const sure = await confirmAction({
      title: t("Delete this session?"),
      body: t`The readings from ${timeOf(session.from, settings)} to ${timeOf(session.to, settings)} are removed for good.`,
      action: t("Delete session"),
    });
    if (!sure) return;
    await api.delete(`/measurements?${query}`);
    picked = picked.filter((one) => keyOf(one) !== keyOf(session));
    toast(t("Session deleted."));
    showMonth();
    showDay();
    showDuel();
  });

  const duelChart = chart();
  const showDuel = guarded(async () => {
    const asked = picked;
    if (!picked.length) {
      duel.replaceChildren();
      return;
    }
    const clear = h("button", { type: "button", class: "button button-small button-quiet", onclick: () => {
      picked = [];
      paintSessions();
      showDuel();
    } }, t("Clear"));
    const head = h("div", { class: "month-head" }, h("h2", {}, t("Comparison")), clear);
    if (picked.length === 1) {
      duel.replaceChildren(head, h("p", { class: "intro" }, t("Pick another session, from this day or any other.")));
      return;
    }
    const results = await Promise.all(picked.map(({ device_id: device, from, to }) => api.get(`/history?from=${from}&to=${to}&device_id=${device}`)));
    if (signal.aborted || asked !== picked) return;
    duel.replaceChildren(head, duelChart.element, table(asked));
    // Everyone starts at zero, right of the numbers.
    const longest = Math.max(...asked.map((one) => one.to - one.from));
    duelChart.show({
      series: results.map((result, index) => ({
        points: pointsOf(result).map((point) => ({ ...point, ts: point.ts - asked[index].from })),
        color: COLORS[index],
        spread: false,
        name: shortDate(asked[index].from),
      })),
      from: longest * -0.05,
      to: longest,
      label: spanOf,
    });
  });

  function table(all) {
    const { names } = settings.zones;
    const difference = (value, first) => (value === first ? "" : ` (${value > first ? "+" : "−"}${Math.abs(value - first)})`);
    const compared = (pick) => (one, index) => `${pick(one)}${index ? difference(pick(one), pick(all[0])) : ""}`;
    const rows = [
      [t("Device"), (one) => context.deviceName(one.device_id)],
      [t("Length"), (one) => spanOf(one.to - one.from)],
      [t("Lowest"), compared((one) => one.min)],
      [t("Average"), compared((one) => round(one.avg))],
      [t("Highest"), compared((one) => one.max)],
      ...names.map((name, index) => [name, (one) => (one.zones_ms[index] ? spanOf(one.zones_ms[index]) : "--")]),
    ];
    const heading = (one, index) => {
      const dot = h("span", { class: "dot" });
      dot.style.background = `var(${COLORS[index]})`;
      return h("th", { scope: "col" }, dot, `${shortDate(one.from)}, ${timeOf(one.from, settings)}`);
    };
    return h(
      "div",
      { class: "table-scroll" },
      h(
        "table",
        {},
        h("thead", {}, h("tr", {}, h("td"), all.map(heading))),
        h("tbody", {}, rows.map(([name, value]) => h("tr", {}, h("th", { scope: "row" }, name), all.map((one, index) => h("td", {}, value(one, index)))))),
      ),
    );
  }

  /** A chart that keeps itself drawn. */
  function chart() {
    const canvas = h("canvas", { class: "chart", role: "img", "aria-label": t("Heart rate over time") });
    let shown;
    let scale;
    const draw = () => {
      if (!shown) return;
      const { from, to, label } = shown;
      const marks = roundTimes(from, to, canvas.clientWidth > 760 ? 10 : 4, shown.isClock);
      scale = drawChart(canvas, { ...shown, marks: marks.map((ts) => ({ ts, text: label(ts) })) });
    };
    const reader = chartReader(canvas, () => scale, (ts, reach) => {
      const found = shown.series.map(({ points, name }) => ({ name, point: nearest(points, ts, reach) })).filter(({ point }) => point);
      if (!found.length) return null;
      const values = found.map(({ name, point }) => `${name ? `${name}: ` : ""}${round(point.bpm)} BPM`).join(", ");
      return { ...found[0].point, text: `${shown.label(found[0].point.ts)}, ${values}` };
    });
    const observer = new ResizeObserver(draw);
    observer.observe(canvas);
    signal.addEventListener("abort", () => observer.disconnect());
    matchMedia("(prefers-color-scheme: dark)").addEventListener("change", draw, { signal });
    const element = h("div", { class: "data-chart" }, canvas, reader);
    return { element, show: (what) => {
      shown = what;
      draw();
    } };
  }

  context.addEventListener("reconnected", () => {
    showMonth();
    showDay();
  }, { signal });
  showMonth();
  showDay();
  showDuel();
}

const stats = (entries) => entries.map(([name, value]) => h("div", {}, h("dt", {}, name), h("dd", {}, value)));
