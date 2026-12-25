"use strict";

const el = (id) => document.getElementById(id);
const PATHS = { overview: "/", listen: "/listen", settings: "/settings", maintenance: "/maintenance" };
const TOKEN_KEY = "esp32auriol.token";
const REFRESH_MS = 3000;

let token = sessionStorage.getItem(TOKEN_KEY) ?? "";
let active = tabAtAddress();
let status = null;
/** The settings as last loaded, to send only what was changed. */
let loaded = null;
let noticeTimer;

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
  if (!response.ok) throw new Error(reply.error || `Request failed (${response.status})`);
  return reply;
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
  el("token").hidden = el("unlock").hidden = Boolean(token);
  el("lock").hidden = !token;
  for (const node of document.querySelectorAll("[data-admin]")) node.hidden = !status.admin;
  if (!status.admin && (active === "settings" || active === "maintenance")) show("overview", false);

  el("device").textContent = `${status.hostname} · v${status.firmware}`;
  document.title = `${status.hostname} · esp32auriol`;
  const { wifi, mqtt, esphome } = status;
  el("facts").replaceChildren(...facts([
    ["Accepts", status.accept_any ? "any sensor" : "listed sensors only"],
    ["MQTT", !mqtt.enabled ? "off" : (mqtt.online ? "connected" : "not connected") + (!mqtt.tls ? "" : mqtt.verify ? ", TLS" : ", TLS, certificate not checked")],
    ["ESPHome", !esphome.enabled ? "off" : `on, ${esphome.clients} connected`],
    ["Address", wifi.address],
    ["Wi-Fi signal", wifi.rssi_dbm == null ? null : `${wifi.rssi_dbm} dBm`],
    ["Running for", lasting(status.uptime_s)],
  ]));
  el("diagnostics").textContent = JSON.stringify(status, null, 2);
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
    card.append(make("p", {},
      make("span", { className: "temperature" + cold, textContent: degrees(sensor.temperature) }),
      make("span", { className: "humidity", textContent: `${sensor.humidity} %` })));
  }
  card.append(make("dl", { className: "facts" }, ...facts([
    ["ID", sensor.id + (sensor.channel ? `, channel ${sensor.channel}` : "")],
    ["Heard", sensor.age_s == null ? null : `${lasting(sensor.age_s)} ago`],
    ["Battery", sensor.battery_low == null ? null : sensor.battery_low ? "Low" : "OK"],
    ["Signal", sensor.rssi_dbm == null ? null : `${sensor.rssi_dbm} dBm, ${sensor.repeats} of ${sensor.copies} copies good`],
  ])));
  return card;
}

async function showSensors() {
  const { sensors } = await api("sensors");
  el("cards").replaceChildren(...sensors.map(sensorCard));
  el("noSensors").hidden = sensors.length > 0;
  el("noSensorsText").textContent = status?.accept_any === false
    ? "Only listed sensors are accepted, and none is listed. Add yours from the Listen page."
    : "No sensor has been heard since the receiver started. They send about once a minute.";
}

function heardRow(item) {
  const { reading } = item;
  const main = reading
    ? `${degrees(reading.temperature)}, ${reading.humidity} %, ID ${reading.id}, channel ${reading.channel}`
      + (reading.battery_low ? ", battery low" : "") + (reading.button ? ", button" : "")
    : `Not accepted: ${item.rejected}`;
  const row = make("article", { className: "panel heard" },
    make("p", { className: reading ? "" : "rejected" }, make("b", { textContent: main })),
    make("p", { className: "hint detail" },
      `${lasting(item.age_s)} ago · ${item.rssi_dbm} dBm · ${item.repeats} of ${item.copies} copies match · `,
      make("code", { textContent: `${item.bits} bits 0x${item.hex}`, title: item.binary })));
  if (reading && !item.listed && status?.admin) {
    const add = make("button", { type: "button", textContent: "Add this sensor" });
    add.addEventListener("click", handle(() => addHeard(reading.id)));
    row.append(add);
  }
  return row;
}

async function showHeard() {
  const { heard } = await api("heard");
  el("heardEmpty").hidden = heard.length > 0;
  // The button belongs to the latest packet of a sensor only.
  const seen = new Set();
  for (const item of heard) {
    if (!item.reading) continue;
    if (seen.has(item.reading.id)) item.listed = true;
    seen.add(item.reading.id);
  }
  el("heard").replaceChildren(...heard.map(heardRow));
}

async function addHeard(id) {
  const name = prompt(`Name for sensor ${id}, for example Freezer:`)?.trim();
  if (!name) return;
  const { sensors } = await api("settings");
  await api("settings", "PATCH", { sensors: [...sensors, { id, name }] });
  notify(`${name} is listed` + (status.accept_any ? ". Any other sensor is still accepted too; see Settings." : "."));
  await showHeard();
}

function sensorRow({ id = "", name = "" } = {}) {
  const remove = make("button", { type: "button", textContent: "Remove" });
  const row = make("tr", {},
    make("td", {}, make("input", { value: id, maxLength: 4, required: true, placeholder: "8B", ariaLabel: "Sensor ID" })),
    make("td", {}, make("input", { value: name, maxLength: 32, required: true, placeholder: "Freezer", ariaLabel: "Sensor name" })),
    make("td", {}, remove));
  remove.addEventListener("click", () => { row.remove(); showTable(); });
  return row;
}

function showTable() {
  el("sensorTable").hidden = !el("sensorRows").children.length;
}

const TEXTS = {
  wifi: ["ssid", "username", "address", "mask", "gateway", "dns"],
  mqtt: ["uri", "username", "topic", "ca"],
};

async function loadSettings() {
  loaded = await api("settings");
  el("config").reset();
  el(loaded.accept_any ? "accept_any" : "accept_listed").checked = true;
  el("sensorRows").replaceChildren(...loaded.sensors.map(sensorRow));
  showTable();
  for (const [group, names] of Object.entries(TEXTS)) {
    for (const name of names) el(`${group}_${name}`).value = loaded[group][name];
    el(`${group}_password_state`).textContent = loaded[group].password_set ? "(set, leave empty to keep)" : "";
  }
  el("mqtt_enabled").checked = loaded.mqtt.enabled;
  el("mqtt_discovery").checked = loaded.mqtt.discovery;
  el("mqtt_verify").checked = loaded.mqtt.verify;
  showVerify();
  el("esphome").checked = loaded.esphome;
  el("hostname").value = loaded.hostname;
  el("hostname").placeholder = status?.hostname ?? "";
  el("ntp").value = loaded.ntp;
  el("admin_token_state").textContent = loaded.admin_token_set ? "(set)" : "(none set)";
  showTopic();
}

function showTopic() {
  el("topicExample").textContent = `${el("mqtt_topic").value}/8B/state`;
}

function showVerify() {
  el("verifyOff").hidden = el("mqtt_verify").checked;
}

async function saveSettings() {
  const patch = {
    hostname: el("hostname").value.trim(),
    ntp: el("ntp").value.trim(),
    esphome: el("esphome").checked,
    accept_any: el("accept_any").checked,
    sensors: [...el("sensorRows").children].map((row) => {
      const [id, name] = row.querySelectorAll("input");
      return { id: id.value.trim(), name: name.value.trim() };
    }),
    mqtt: { enabled: el("mqtt_enabled").checked, discovery: el("mqtt_discovery").checked, verify: el("mqtt_verify").checked },
    wifi: {},
  };
  for (const [group, names] of Object.entries(TEXTS)) {
    for (const name of names) {
      const value = el(`${group}_${name}`).value;
      patch[group][name] = name === "ssid" ? value : value.trim();
    }
    const password = el(`${group}_password`).value;
    if (password) patch[group].password = password;
  }
  const newToken = el("admin_token").value;
  if (newToken) patch.admin_token = newToken;
  if (!patch.accept_any && !patch.sensors.length
    && !confirm("Only listed sensors would be accepted, and none is listed. Save anyway?")) return;
  if (patch.wifi.ssid !== loaded.wifi.ssid && loaded.wifi.ssid
    && !confirm(`Move the receiver from ${loaded.wifi.ssid} to ${patch.wifi.ssid || "no network"}?`)) return;

  const { restarting } = await api("settings", "PATCH", patch);
  if (newToken) setToken(newToken);
  notify(restarting ? "Saved. The receiver is restarting." : "Saved.");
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
      try { reply = JSON.parse(request.responseText); } catch { /* not from the receiver */ }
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
  if (address && location.pathname !== PATHS[id]) history.pushState(null, "", PATHS[id]);
  for (const section of document.querySelectorAll("main > section")) section.hidden = section.id !== id;
  for (const link of document.querySelectorAll("[data-tab]")) {
    if (link.dataset.tab === id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  if (id === "overview") await showSensors();
  if (id === "listen") await showHeard();
  if (id === "settings") await loadSettings();
}

async function refresh() {
  try {
    status = await api("status");
  } catch {
    status = null;
  }
  showStatus();
}

function bind() {
  for (const link of document.querySelectorAll("[data-tab], [data-tab-link]")) {
    link.addEventListener("click", handle(() => show(link.dataset.tab ?? link.dataset.tabLink)));
  }
  el("login").addEventListener("submit", handle(async () => {
    setToken(el("token").value.trim());
    el("token").value = "";
    await refresh();
    // The address may name a page that needed the token.
    if (status?.admin) await show(tabAtAddress(), false);
  }));
  el("lock").addEventListener("click", handle(async () => { setToken(""); await refresh(); }));
  el("addSensor").addEventListener("click", () => { el("sensorRows").append(sensorRow()); showTable(); });
  el("mqtt_topic").addEventListener("input", showTopic);
  el("mqtt_verify").addEventListener("change", showVerify);
  el("config").addEventListener("submit", handle(saveSettings));
  el("update").addEventListener("submit", handle(async () => {
    const { version } = await uploadFirmware();
    notify(`Version ${version} is installed. The receiver is restarting.`);
  }));
  el("restart").addEventListener("click", handle(async () => {
    await api("restart", "POST", {});
    notify("The receiver is restarting.");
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
      if (status && active === "overview") await showSensors();
      if (status && active === "listen") await showHeard();
    } catch { /* the badge shows it */ }
  }
  setTimeout(tick, REFRESH_MS);
}

bind();
refresh().then(() => show(active, false)).catch((error) => notify(error.message)).finally(() => setTimeout(tick, REFRESH_MS));
