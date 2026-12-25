import { openStream } from "./stream.js";
import { WidgetView } from "./widget-view.js";

const host = document.getElementById("widget");
const view = new WidgetView(host);
const token = location.pathname.split("/")[2];

openStream("/ws/widget", {
  hello: { type: "auth", token },
  onMessage(message) {
    if (message.type === "config") view.setWidget(message.widget);
    else if (message.type === "recent") view.setRecent(message.points);
    else if (message.type === "hr") view.setReading(message);
    else if (message.type === "event") view.trigger(message.name);
    else if (message.type === "idle") view.setIdle();
  },
  onRefused() {
    view.destroy();
    // Never put an error message on someone's stream. Browsers get an explanation.
    if (window.obsstudio) return;
    const notice = document.createElement("p");
    notice.className = "notice";
    notice.textContent = "This widget link no longer works. Copy the current one from the Widgets page of your dashboard.";
    host.append(notice);
  },
});
