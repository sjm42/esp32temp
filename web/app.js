"use strict";

const el = (id) => document.getElementById(id);
const PATHS = { overview: "/", listen: "/listen", transmitting: "/transmit", settings: "/settings", maintenance: "/maintenance" };
const TOKEN_KEY = "esp32temp.token";
const REFRESH_MS = 5000;

let token = sessionStorage.getItem(TOKEN_KEY) ?? "";
let active = tabAtAddress();
let status = null;
/** The settings as last loaded, to send only what was changed. */
let loaded = null;
let noticeTimer;
/** What the Listen page shows, newest first, and the rows it is shown in. */
let heardItems = [];
let heardRows = new Map();
let paused = false;
/** On a device without settings, all of them were asked for. */
let allSettings = false;

/** Stands for a password that the device has and the page has not. */
const STAND_IN = "••••••••";

function tabAtAddress() {
  return Object.keys(PATHS).find((id) => PATHS[id] === location.pathname) ?? "overview";
}

function setToken(value) {
  token = value;
  if (token) sessionStorage.setItem(TOKEN_KEY, token);
  else sessionStorage.removeItem(TOKEN_KEY);
}

function notify(message, seconds = 7) {
  el("notice").textContent = message;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { el("notice").textContent = ""; }, seconds * 1000);
}

/** An event handler that shows errors to the user. */
function handle(action) {
  return async (event) => {
    event?.preventDefault();
    try {
      await action(event);
    } catch (error) {
      notify(error.message);
    }
  };
}

/** An element with properties and children. Text from the device is always set as text, never as markup. */
function make(tag, properties = {}, ...children) {
  const node = Object.assign(document.createElement(tag), properties);
  node.append(...children);
  return node;
}

async function api(path, method = "GET", body) {
  const headers = {};
  if (token) headers.Authorization = "Bearer " + token;
  if (method !== "GET") headers["Content-Type"] = "application/json";
  const response = await fetch("/api/v1/" + path, {
    method, headers, cache: "no-store", body: body === undefined ? undefined : JSON.stringify(body),
  });
  const reply = await response.json().catch(() => ({}));
  if (!response.ok) throw Object.assign(new Error(reply.error || `Request failed (${response.status})`), { code: response.status });
  return reply;
}

/** The time of day here, with the date if it was not today. Empty while the device does not know the time. */
function clock(time) {
  if (!time) return "";
  const date = new Date(time);
  return date.toDateString() === new Date().toDateString() ? date.toLocaleTimeString() : date.toLocaleString();
}

function lasting(seconds) {
  if (seconds < 120) return `${seconds} s`;
  if (seconds < 7200) return `${Math.floor(seconds / 60)} min`;
  if (seconds < 172800) return `${Math.floor(seconds / 3600)} h`;
  return `${Math.floor(seconds / 86400)} days`;
}

const degrees = (value) => `${value.toFixed(1).replace("-", "−")} °C`;

function badge(id, state, text) {
  el(id).dataset.state = state;
  el(id).textContent = text;
}

function facts(list) {
  return list.filter(([, value]) => value != null).flatMap(([name, value]) =>
    [make("dt", { textContent: name }), make("dd", { textContent: value })]);
}

function showStatus() {
  if (!status) {
    badge("modeBadge", "bad", "Not answering");
    return;
  }
  if (status.updating) badge("modeBadge", "warn", "Updating");
  else if (status.setup) badge("modeBadge", "warn", "Setup network");
  else badge("modeBadge", "on", "Online");

  const open = status.admin && !status.admin_token_set;
  if (token && !status.admin) {
    setToken("");
    notify("The admin token was not accepted");
  }
  badge("accessBadge", open ? "warn" : status.admin ? "on" : "off",
    open ? "No admin token set" : status.admin ? "Admin" : "Locked");
  el("login").hidden = open;
  el("token").parentElement.hidden = el("unlock").hidden = Boolean(token);
  el("lock").hidden = !token;
  for (const node of document.querySelectorAll("[data-admin]")) node.hidden = !status.admin;
  // It does one or the other.
  document.querySelector('[data-tab="listen"]').hidden = status.transmit;
  document.querySelector('[data-tab="transmitting"]').hidden = !status.transmit;
  document.body.classList.toggle("first", isFirst());
  if (!status.admin && (active === "settings" || active === "maintenance")) show("overview", false);

  el("device").textContent = `${status.hostname} · v${status.firmware}`;
  document.title = `${status.hostname} · esp32temp`;
  const { wifi, mqtt, esphome } = status;
  el("facts").replaceChildren(...facts([
    ["Radio", status.radio + (["off", "transmitting"].includes(status.radio) ? "" : status.accept_any ? ", any sensor accepted" : ", named sensors accepted")],
    ["Wired sensors on", gpios()],
    ["MQTT", !mqtt.enabled ? "off" : (mqtt.online ? "connected" : "not connected") + (!mqtt.tls ? "" : mqtt.verify ? ", TLS" : ", TLS, certificate not checked")],
    ["ESPHome", !esphome.enabled ? "off" : `on, ${esphome.clients} connected`],
    ["Address", wifi.address],
    ["Wi-Fi signal", wifi.rssi_dbm == null ? null : `${wifi.rssi_dbm} dBm`],
    ["Running for", lasting(status.uptime_s)],
  ]));
  el("diagnostics").textContent = JSON.stringify(status, null, 2);
}

/** Nothing is set yet: only what is needed to begin is shown. */
function isFirst() {
  return Boolean(status?.first_setup && status.admin && !allSettings);
}

function gpios() {
  return "GPIO " + (status?.wired.gpios ?? []).join(", ");
}

function sensorCard(sensor) {
  const state = sensor.online ? "on" : sensor.age_s == null ? "off" : "bad";
  const text = sensor.online ? "Online" : sensor.age_s == null ? "Not heard yet" : "Offline";
  const label = make("span", { className: "badge", textContent: text });
  label.dataset.state = state;
  const card = make("article", { className: "panel" + (sensor.online ? "" : " card-offline") },
    make("h2", {}, make("span", { textContent: sensor.name }), label));
  if (sensor.temperature != null) {
    const cold = sensor.temperature < 0 ? " cold" : "";
    const values = make("p", {},
      make("span", { className: "temperature" + cold, textContent: degrees(sensor.temperature) }));
    if (sensor.humidity != null) {
      values.append(make("span", { className: "humidity", textContent: `${sensor.humidity} %` }));
    }
    card.append(values);
  }
  card.append(make("dl", { className: "facts" }, ...facts([
    ["ID", sensor.id + (sensor.channel ? `, channel ${sensor.channel}` : "")],
    ["Pin", sensor.gpio == null ? null : `GPIO ${sensor.gpio}`],
    [sensor.source === "wired" ? "Read" : "Heard", sensor.age_s == null ? null
      : `${lasting(sensor.age_s)} ago${sensor.last_heard ? `, ${clock(sensor.last_heard)}` : ""}`],
    ["Battery", sensor.battery_low == null ? null : sensor.battery_low ? "Low" : "OK"],
    ["Signal", sensor.rssi_dbm == null ? null : `${sensor.rssi_dbm} dBm, ${sensor.repeats} of ${sensor.copies} copies good`],
  ])));
  // One that is online would only come back.
  if (status?.admin && !sensor.named && !sensor.online) {
    const forget = make("button", { type: "button", textContent: "Forget", title: "It comes back if it is heard again" });
    forget.addEventListener("click", handle(async () => {
      await api(`sensors/${sensor.id}`, "DELETE");
      await showSensors();
    }));
    card.append(forget);
  }
  return card;
}

async function showSensors() {
  const { sensors } = await api("sensors");
  el("cards").replaceChildren(...sensors.map(sensorCard));
  el("noSensors").hidden = sensors.length > 0;
  const wired = `No DS18B20 has been found on ${gpios()}. `;
  el("noSensorsText").textContent = wired + (status?.radio === "off" ? "The radio is off."
    : status?.radio === "not found" ? "The radio does not answer: check its wiring, or turn it off in Settings."
      : status?.radio === "transmitting" ? "The radio transmits and receives no sensors."
      : status?.accept_any === false ? "Only named wireless sensors are accepted, and none is named. Add yours from the Listen page."
        : "No wireless sensor has been heard since the start. They send about once a minute.");
}

function heardRow(item) {
  const { reading } = item;
  const main = reading
    ? `${degrees(reading.temperature)}, ${reading.humidity == null ? "" : `${reading.humidity} %, `}${reading.humidity_unverified == null ? "" : `${reading.humidity_unverified} % (unverified), `}${reading.id}, channel ${reading.channel}`
      + (reading.battery_low ? ", battery low" : "") + (reading.button ? ", button" : "")
    : `Not accepted: ${item.rejected}`;
  const name = item.name ? [make("b", { className: "name", textContent: item.name }), " "] : [];
  const row = make("article", { className: "panel heard" },
    make("p", { className: reading ? "" : "rejected" }, ...name, make("b", { textContent: main })),
    make("p", { className: "hint detail" },
      item.heard_at ? `${clock(item.heard_at)} · ` : "", make("span", { className: "age" }), ` ago · ${item.rssi_dbm} dBm · ${item.repeats} of ${item.copies} copies match · `,
      make("code", { textContent: `${item.bits} bits 0x${item.hex}`, title: item.binary })));
  if (item.addable) {
    const buttons = make("div", { className: "add" });
    const add = (id, textContent) => {
      const button = make("button", { type: "button", textContent });
      button.addEventListener("click", handle(() => addHeard(id)));
      buttons.append(button);
    };
    // Its own ID may change with the batteries.
    if (reading.any_id) {
      // prologue-1-XX is for one channel, rubicson-XX for all.
      const byChannel = reading.any_id.split("-").length > 2;
      add(reading.any_id, byChannel ? `Add whichever is on channel ${reading.channel}` : "Add whichever of this type is on");
    }
    add(reading.id, reading.any_id ? "Add this ID only" : "Add this sensor");
    if (item.replaces) {
      const button = make("button", { type: "button", textContent: "Replace a sensor…" });
      button.addEventListener("click", handle(() => askReplace(reading)));
      buttons.append(button);
    }
    row.append(buttons);
  }
  return row;
}

function sendingCard(item) {
  const card = make("article", { className: "panel" },
    make("h2", { textContent: item.id }),
    make("p", {}, make("span", { className: "temperature" + (item.temperature < 0 ? " cold" : ""), textContent: degrees(item.temperature) })),
    make("dl", { className: "facts" }, ...facts([
      ["Humidity", item.humidity == null ? null : `${item.humidity} %`],
      ["Channel", item.channel],
      ["Source", item.topic],
      ["Value from", `${lasting(item.age_s)} ago`],
      ["Sent until", item.keep ? "stopped" : `${lasting(item.max_age_s)} old`],
      ["Battery", item.battery_low ? "Low" : "OK"],
      ["Next", `in ${item.next_s} s`],
      ["Transmissions", item.sent],
    ])));
  // One with a topic would come back with its next value. It is removed in Settings.
  if (status?.admin && !item.topic) {
    const stop = make("button", { type: "button", textContent: "Stop" });
    stop.addEventListener("click", handle(async () => {
      await api(`transmit/${item.id}`, "DELETE");
      await showSending();
    }));
    card.append(stop);
  }
  return card;
}

function waitingCard(item) {
  return make("article", { className: "panel card-offline" },
    make("h2", { textContent: item.id }),
    make("p", { textContent: "Not sent: no current value" }),
    make("dl", { className: "facts" }, ...facts([["Source", item.topic]])));
}

async function showSending() {
  const { sending, waiting } = await api("transmit");
  el("transmitState").textContent = !status?.transmit ? "The device is set to receive. This can be changed in Settings."
    : status.radio === "off" ? "The radio is off in Settings."
      : status.radio === "not found" ? "The radio does not answer. Check its wiring."
        : sending.length ? "The device acts as these wireless sensors."
          : "Nothing is sent, as there are no values." + (status.admin ? "" : " Unlock with the admin token to send one.");
  if (!el("sendId").value) {
    // A new value is most likely for a sensor that is sent already.
    el("sendId").value = sending.find((item) => !item.topic)?.id ?? "rubicson-" + Math.floor(Math.random() * 256).toString(16).toUpperCase().padStart(2, "0");
  }
  showSendFields();
  el("sendingCards").replaceChildren(...sending.map(sendingCard), ...waiting.map(waitingCard));
}

/** The others have it in their ID, or none at all. */
const needsChannel = (id) => /^\s*auriol/i.test(id);

function showSendFields() {
  const id = el("sendId").value;
  el("sendHumidityBox").hidden = /^\s*rubicson/i.test(id);
  el("sendChannelBox").hidden = !needsChannel(id);
}

async function sendValue() {
  const id = el("sendId").value.trim();
  const value = { id, temperature: Number(el("sendTemperature").value), battery_low: el("sendBatteryLow").checked, keep: true };
  if (!/^rubicson/i.test(id) && el("sendHumidity").value) value.humidity = Number(el("sendHumidity").value);
  if (needsChannel(id)) value.channel = Number(el("sendChannel").value);
  await api("transmit", "POST", value);
  notify(`${id} has the new value.`);
  await showSending();
}

async function showHeard() {
  if (paused) return;
  const { heard } = await api("heard");
  // Paused while the answer was on its way.
  if (paused) return;
  heardItems = heard;
  el("heardEmpty").hidden = heard.length > 0;
  el("heardEmpty").textContent = status?.radio === "off" ? "The radio is off in Settings."
    : status?.radio === "not found" ? "The radio does not answer. Check its wiring."
      : status?.radio === "transmitting" ? "The radio transmits and hears nothing. This can be changed in Settings."
      : "Listening. Nothing heard since the start.";
  drawHeard();
}

/** Keeps the rows that are there already, so that a button does not vanish while it is pressed. */
function drawHeard() {
  const seen = new Set();
  const rows = new Map();
  for (const item of heardItems) {
    const { age_s, ...rest } = item;
    const id = item.reading?.id;
    // The buttons belong to the latest packet of a sensor only.
    const addable = Boolean(id && !item.listed && !seen.has(id) && status?.admin);
    seen.add(id);
    const replaces = addable && status.named > 0;
    const key = JSON.stringify([rest, addable, replaces]);
    const row = heardRows.get(key) ?? heardRow({ ...rest, addable, replaces });
    row.querySelector(".age").textContent = lasting(age_s);
    rows.set(key, row);
  }
  heardRows = rows;
  const list = el("heard");
  let next = list.firstChild;
  for (const row of rows.values()) {
    if (row === next) next = next.nextSibling;
    else list.insertBefore(row, next);
  }
  while (next) {
    const old = next;
    next = next.nextSibling;
    old.remove();
  }
}

function setPaused(value) {
  paused = value;
  el("pause").textContent = paused ? "Resume" : "Pause";
  el("pauseState").textContent = paused ? `Paused at ${new Date().toLocaleTimeString()}. The list stands still.` : "";
}

/** After a sensor was added. A paused list keeps its entries, and only learns the names. */
async function showNames() {
  if (!paused) return showHeard();
  const { sensors } = await api("settings");
  const { heard } = await api("heard");
  const known = new Map(heard.filter((item) => item.reading).map((item) => [item.reading.id, item]));
  for (const item of heardItems) {
    const id = item.reading?.id;
    const name = known.get(id)?.name ?? sensors.find((sensor) => sensor.id === id)?.name;
    if (name) Object.assign(item, { name, listed: true });
  }
  drawHeard();
}

async function addHeard(id) {
  const name = prompt(`Name for sensor ${id}, for example Freezer:`)?.trim();
  if (!name) return;
  const { sensors } = await api("settings");
  await api("settings", "PATCH", { sensors: [...sensors, { id, name }] });
  notify(`${name} is added` + (status.accept_any ? ". Any other sensor is still accepted too; see Settings." : ".")
    + (humidityUnverified(id) ? " Its humidity is left out until you tick it in Settings." : ""));
  await showNames();
}

/** Another sensor, or the same one with an ID that changed with its batteries, for one that has a name. */
async function askReplace(reading) {
  const { sensors: named } = await api("settings");
  const { sensors } = await api("sensors");
  const age = (id) => sensors.find((sensor) => sensor.id === id)?.age_s ?? Infinity;
  // The one to replace has probably been silent for the longest time.
  const silentFirst = [...named].sort((a, b) => age(b.id) === age(a.id) ? 0 : age(b.id) - age(a.id));
  el("replaceOld").replaceChildren(...silentFirst.map(({ id, name }) => make("option", {
    value: id, textContent: `${name} (${id}, ${age(id) === Infinity ? "not heard since the start" : `heard ${lasting(age(id))} ago`})`,
  })));
  el("replaceNew").textContent = `The new one is ${reading.id}, now at ${degrees(reading.temperature)}.`;
  el("replaceIds").hidden = !reading.any_id;
  el("replaceThis").nextElementSibling.textContent = `Only this one, ${reading.id}`;
  const byChannel = reading.any_id?.split("-").length > 2;
  el("replaceAny").nextElementSibling.textContent = (byChannel ? `Whichever is on channel ${reading.channel}, ` : "Whichever of this type is on, ") + reading.any_id;
  const suggest = () => { el(reading.any_id && el("replaceOld").value.endsWith("-XX") ? "replaceAny" : "replaceThis").checked = true; };
  suggest();
  el("replaceOld").onchange = suggest;
  const dialog = el("replace");
  dialog.returnValue = "";
  dialog.onclose = handle(async () => {
    if (dialog.returnValue !== "replace") return;
    const old = el("replaceOld").value;
    const id = el("replaceAny").checked ? reading.any_id : reading.id;
    // The list may have changed meanwhile.
    const { sensors } = await api("settings");
    const place = sensors.find((sensor) => sensor.id === old);
    if (!place) throw new Error(`${old} is no longer in the list`);
    place.id = id;
    // These keep their ID, so it is another sensor.
    delete place.humidity;
    await api("settings", "PATCH", { sensors });
    notify(`${place.name} is now ${id}.`);
    await showNames();
  });
  dialog.showModal();
}

/** Some sensors of this kind send a wrong humidity. They have no channel switch and are always on channel 1. */
function humidityUnverified(id) {
  return /^\s*bresser-1-/i.test(id);
}

function sensorRow({ id = "", name = "", humidity = false } = {}) {
  const remove = make("button", { type: "button", textContent: "Remove" });
  const tick = make("label", { className: "choice", hidden: !humidityUnverified(id) },
    make("input", { type: "checkbox", checked: humidity }), " Humidity");
  const row = make("tr", {},
    make("td", {}, make("input", { value: id, maxLength: 32, required: true, spellcheck: false, placeholder: "auriol-8B", ariaLabel: "Sensor ID" })),
    make("td", {}, make("input", { value: name, maxLength: 32, required: true, placeholder: "Freezer", ariaLabel: "Sensor name" }), tick),
    make("td", {}, remove));
  const input = row.querySelector("input");
  input.addEventListener("input", () => { tick.hidden = !humidityUnverified(input.value); });
  remove.addEventListener("click", () => { row.remove(); showTable(); });
  return row;
}

function showTable() {
  el("sensorTable").hidden = !el("sensorRows").children.length;
}

function relayRow({ topic = "", id = "", max_age_min = 10, channel = 1 } = {}) {
  const remove = make("button", { type: "button", textContent: "Remove" });
  const select = make("select", {}, ...[1, 2, 3].map((n) => make("option", { textContent: n, selected: n === channel })));
  const box = make("label", { hidden: !needsChannel(id) }, "Channel", select);
  const row = make("tr", {},
    make("td", {}, make("input", { value: topic, maxLength: 128, required: true, spellcheck: false, placeholder: "esp32temp/freezer", ariaLabel: "MQTT topic" })),
    make("td", {}, make("input", { value: id, maxLength: 32, required: true, spellcheck: false, placeholder: "rubicson-5A", ariaLabel: "Sensor to act as" }), box),
    make("td", {}, make("input", { type: "number", value: max_age_min, min: 1, max: 1440, required: true, ariaLabel: "Minutes" })),
    make("td", {}, remove));
  const sensor = row.querySelectorAll("input")[1];
  sensor.addEventListener("input", () => { box.hidden = !needsChannel(sensor.value); });
  remove.addEventListener("click", () => { row.remove(); showRelays(); });
  return row;
}

function showRelays() {
  el("relays").hidden = !el("transmit").checked;
  // An empty field that cannot be seen would keep the form from being sent.
  if (el("relays").hidden) for (const row of [...el("relayRows").children]) if (!row.querySelector("input").value) row.remove();
  el("relayTable").hidden = !el("relayRows").children.length;
}

const TEXTS = {
  wifi: ["ssid", "username", "address", "mask", "gateway", "dns"],
  mqtt: ["uri", "username", "topic", "ca"],
};

/** Dots for a secret that is set. It is fetched only when the eye is pressed, as the connection is not encrypted. */
function showStored(input, set) {
  input.value = set ? STAND_IN : "";
  input.dataset.stored = set ? "yes" : "";
  setEye(input, false);
}

function setEye(input, open) {
  input.type = open ? "text" : "password";
  const button = input.nextElementSibling;
  button.setAttribute("aria-pressed", open);
  button.title = open ? "Hide" : "Show";
}

async function pressEye(input) {
  const open = input.type === "password";
  if (open && input.dataset.stored && input.value === STAND_IN) {
    const [group, name] = input.id.split("_");
    const value = (await api("settings/secrets"))[group][name];
    // Unless something was typed meanwhile.
    if (input.value === STAND_IN) input.value = value;
  }
  setEye(input, open);
}

function addEyes() {
  for (const input of document.querySelectorAll("[data-secret]")) {
    const box = make("span", { className: "secret" });
    input.before(box);
    box.append(input, el("eye").content.cloneNode(true));
    box.querySelector("button").addEventListener("click", handle(() => pressEye(input)));
    // The first key replaces the dots as a whole.
    input.addEventListener("beforeinput", () => {
      if (input.dataset.stored && input.value === STAND_IN) input.value = "";
      input.dataset.stored = "";
    });
    input.addEventListener("input", () => { input.dataset.stored = ""; });
  }
}

const brokerHost = (uri) => uri.trim().replace(/^.*?:\/\//, "").replace(/:\d*$/, "").toLowerCase();

/** The device never sends the password of one network or broker to another, so it is not shown for another either. */
function followPlace(group) {
  const input = el(`${group}_password`);
  if (!loaded || !input.dataset.stored) return;
  const moved = group === "wifi" ? el("wifi_ssid").value !== loaded.wifi.ssid
    : brokerHost(el("mqtt_uri").value) !== brokerHost(loaded.mqtt.uri);
  if (moved) input.value = "";
  else if (!input.value) showStored(input, true);
}

async function loadSettings() {
  loaded = await api("settings");
  el("config").reset();
  el(loaded.accept_any ? "accept_any" : "accept_listed").checked = true;
  el("sensorRows").replaceChildren(...loaded.sensors.map(sensorRow));
  showTable();
  for (const [group, names] of Object.entries(TEXTS)) {
    for (const name of names) el(`${group}_${name}`).value = loaded[group][name];
    showStored(el(`${group}_password`), loaded[group].password_set);
  }
  el("mqtt_enabled").checked = loaded.mqtt.enabled;
  el("mqtt_discovery").checked = loaded.mqtt.discovery;
  el("mqtt_verify").checked = loaded.mqtt.verify;
  showVerify();
  el("esphome").checked = loaded.esphome;
  el("radio").checked = loaded.radio;
  el("transmit").checked = loaded.transmit;
  el("relayRows").replaceChildren(...loaded.relays.map(relayRow));
  showRelays();
  el("wiredPins").textContent = gpios();
  el("wired_interval_s").value = loaded.wired.interval_s;
  el("wired_retries").value = loaded.wired.retries;
  el("hostname").value = loaded.hostname;
  el("hostname").placeholder = status?.hostname ?? "";
  el("ntp").value = loaded.ntp;
  // Always empty: the device has only a hash of the token, and this field is for a new one.
  showStored(el("admin_token"), false);
  // Without a token, nothing could be changed once the device has joined the network.
  el("admin_token").required = isFirst() && !loaded.admin_token_set;
  el("wifi_ssid").required = isFirst();
  el("save").textContent = isFirst() ? "Save and connect" : "Save settings";
  showTopic();
}

function showTopic() {
  el("topicExample").textContent = `${el("mqtt_topic").value}/freezer`;
}

function showVerify() {
  el("verifyOff").hidden = el("mqtt_verify").checked;
}

async function saveSettings() {
  const patch = {
    hostname: el("hostname").value.trim(),
    ntp: el("ntp").value.trim(),
    esphome: el("esphome").checked,
    radio: el("radio").checked,
    transmit: el("transmit").checked,
    relays: [...el("relayRows").children].map((row) => {
      const [topic, id, minutes] = row.querySelectorAll("input");
      return { topic: topic.value.trim(), id: id.value.trim(), max_age_min: Number(minutes.value), channel: Number(row.querySelector("select").value) };
    }),
    wired: { interval_s: Number(el("wired_interval_s").value), retries: Number(el("wired_retries").value) },
    accept_any: el("accept_any").checked,
    sensors: [...el("sensorRows").children].map((row) => {
      const [id, name, humidity] = row.querySelectorAll("input");
      return { id: id.value.trim(), name: name.value.trim(), humidity: humidity.checked && humidityUnverified(id.value) };
    }),
    mqtt: { enabled: el("mqtt_enabled").checked, discovery: el("mqtt_discovery").checked, verify: el("mqtt_verify").checked },
    wifi: {},
  };
  for (const [group, names] of Object.entries(TEXTS)) {
    for (const name of names) {
      const value = el(`${group}_${name}`).value;
      patch[group][name] = name === "ssid" ? value : value.trim();
    }
    const password = el(`${group}_password`);
    if (!password.dataset.stored) patch[group].password = password.value;
  }
  const newToken = el("admin_token").value;
  if (newToken) patch.admin_token = newToken;
  if (patch.radio && !patch.transmit && !patch.accept_any && !patch.sensors.some((sensor) => sensor.id.includes("-"))
    && !confirm("Only named wireless sensors would be accepted, and none is named. Save anyway?")) return;
  if (patch.wifi.ssid !== loaded.wifi.ssid && loaded.wifi.ssid
    && !confirm(`Move the device from ${loaded.wifi.ssid} to ${patch.wifi.ssid || "no network"}?`)) return;

  const first = isFirst();
  const { restarting } = await api("settings", "PATCH", patch);
  if (newToken) setToken(newToken);
  if (first && restarting) {
    const address = `http://${patch.hostname || status.hostname}.local/`;
    el("joinedNetwork").textContent = patch.wifi.ssid;
    el("joinedAddress").textContent = el("joinedAddress").href = address;
    el("config").hidden = true;
    el("joined").hidden = false;
    return;
  }
  notify(restarting ? "Saved. The device is restarting." : "Saved.");
  if (!restarting) {
    await refresh();
    await loadSettings();
  }
}

/** fetch() cannot report the progress of an upload. */
function uploadFirmware() {
  const file = el("file").files[0];
  const request = new XMLHttpRequest();
  request.open("POST", "/api/v1/firmware");
  if (token) request.setRequestHeader("Authorization", "Bearer " + token);
  request.setRequestHeader("Content-Type", "application/octet-stream");
  request.upload.addEventListener("progress", (event) => { el("progress").value = 100 * event.loaded / event.total; });
  el("progress").hidden = false;
  el("upload").disabled = true;
  return new Promise((resolve, reject) => {
    request.addEventListener("load", () => {
      let reply = {};
      try { reply = JSON.parse(request.responseText); } catch { /* not from the device */ }
      if (request.status === 200) resolve(reply);
      else reject(new Error(reply.error || `The update failed (${request.status})`));
    });
    request.addEventListener("error", () => reject(new Error("The connection was lost during the update")));
    request.send(file);
  }).finally(() => {
    el("progress").hidden = true;
    el("upload").disabled = false;
  });
}

async function show(id, address = true) {
  active = id;
  setPaused(false);
  if (address && location.pathname !== PATHS[id]) history.pushState(null, "", PATHS[id]);
  for (const section of document.querySelectorAll("main > section")) section.hidden = section.id !== id;
  for (const link of document.querySelectorAll("[data-tab]")) {
    if (link.dataset.tab === id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  if (id === "overview") await showSensors();
  if (id === "listen") await showHeard();
  if (id === "transmitting") await showSending();
  if (id === "settings") await loadSettings();
}

async function refresh() {
  try {
    status = await api("status");
  } catch (error) {
    // During an update it answers nothing else.
    status = error.code === 503 && status ? { ...status, updating: true } : null;
  }
  showStatus();
}

function bind() {
  addEyes();
  for (const link of document.querySelectorAll("[data-tab], [data-tab-link]")) {
    link.addEventListener("click", handle(() => show(link.dataset.tab ?? link.dataset.tabLink)));
  }
  el("login").addEventListener("submit", handle(async () => {
    setToken(el("token").value.trim());
    el("token").value = "";
    setEye(el("token"), false);
    await refresh();
    // The address may name a page that needed the token.
    if (status?.admin) await show(tabAtAddress(), false);
  }));
  el("lock").addEventListener("click", handle(async () => { setToken(""); await refresh(); }));
  el("pause").addEventListener("click", handle(async () => {
    setPaused(!paused);
    await showHeard();
  }));
  el("sendValue").addEventListener("submit", handle(sendValue));
  el("addSensor").addEventListener("click", () => { el("sensorRows").append(sensorRow()); showTable(); });
  el("mqtt_topic").addEventListener("input", showTopic);
  el("transmit").addEventListener("change", showRelays);
  el("sendId").addEventListener("input", showSendFields);
  el("addRelay").addEventListener("click", () => { el("relayRows").append(relayRow()); showRelays(); });
  el("wifi_ssid").addEventListener("input", () => followPlace("wifi"));
  el("mqtt_uri").addEventListener("input", () => followPlace("mqtt"));
  el("showAll").addEventListener("click", handle(async () => {
    allSettings = true;
    showStatus();
    await show("settings");
  }));
  el("mqtt_verify").addEventListener("change", showVerify);
  el("config").addEventListener("submit", handle(saveSettings));
  el("update").addEventListener("submit", handle(async () => {
    const { version } = await uploadFirmware();
    notify(`Version ${version} is installed. The device is restarting.`);
  }));
  el("updateUrl").addEventListener("submit", handle(async () => {
    el("download").disabled = true;
    notify("Downloading. This takes a minute.", 200);
    try {
      const { version } = await api("firmware/url", "POST", {
        url: el("firmwareUrl").value.trim(), verify: el("firmwareVerify").checked,
      });
      notify(`Version ${version} is installed. The device is restarting.`);
    } finally {
      el("download").disabled = false;
    }
  }));
  el("restart").addEventListener("click", handle(async () => {
    await api("restart", "POST", {});
    notify("The device is restarting.");
  }));
  el("reset").addEventListener("submit", handle(async () => {
    if (el("resetConfirm").value.trim().toLowerCase() !== status?.device) throw new Error("That is not the device ID");
    await api("factory-reset", "POST", {});
    notify("The settings are erased. Join the setup network to start again.", 60);
  }));
  addEventListener("popstate", handle(() => show(tabAtAddress(), false)));
}

async function tick() {
  if (!document.hidden) {
    await refresh();
    try {
      const serving = status && !status.updating;
      if (serving && active === "overview") await showSensors();
      if (serving && active === "listen") await showHeard();
      if (serving && active === "transmitting") await showSending();
    } catch { /* the badge shows it */ }
  }
  setTimeout(tick, REFRESH_MS);
}

bind();
refresh().then(() => show(isFirst() ? "settings" : active, false)).catch((error) => notify(error.message)).finally(() => setTimeout(tick, REFRESH_MS));
