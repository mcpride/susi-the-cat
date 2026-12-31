// Dialog with the properties of a source, as in the GUI. The fields come from the extension.
import type { FromSheet } from "../protocol";
import type { Field, SourceForm } from "../susi";
import { el } from "./common";

type Input = HTMLInputElement | HTMLSelectElement;

export function showSourceForm(form: SourceForm, text: (key: string) => string, post: (message: FromSheet) => void): void {
  document.querySelector("dialog")?.remove();
  const inputs = new Map<string, Input>();
  const fields = el("div", { className: "fields" }, ...form.fields.flatMap((f) => show(f, inputs)));
  // An input can depend on a checkbox.
  const update = () => {
    for (const { id, needs } of form.fields) {
      const input = id && inputs.get(id);
      const needed = needs && inputs.get(needs);
      if (input && needed instanceof HTMLInputElement) {
        input.disabled = !needed.checked;
      }
    }
  };
  fields.addEventListener("change", update);
  update();

  const cancel = el("button", { type: "button", className: "secondary", textContent: text("cancel") });
  const ok = el("button", { type: "submit", textContent: "OK" });
  const title = el("h2", { id: "form-title", textContent: form.title });
  const content = el("form", {}, title, fields, el("div", { className: "buttons" }, ok, cancel));
  const dialog = el("dialog", { id: "source-form" }, content);
  dialog.setAttribute("aria-labelledby", title.id);
  cancel.addEventListener("click", () => dialog.close());
  dialog.addEventListener("close", () => dialog.remove());
  content.addEventListener("submit", (e) => {
    e.preventDefault();
    const values = Object.fromEntries([...inputs].map(([id, input]) => [id, valueOf(input)]));
    post({ type: "edit", revision: form.revision, edit: { kind: "sourceProps", source: form.source, values } });
    dialog.close();
  });
  document.body.append(dialog);
  dialog.showModal();
}

function show(field: Field, inputs: Map<string, Input>): HTMLElement[] {
  const { id, label, value } = field;
  if (!id) {
    // Information: a value with its label, a heading or a note.
    if (label && value) {
      return [el("span", { textContent: label }), el("output", { textContent: String(value) })];
    }
    return [label ? el("h3", { className: "wide", textContent: label }) : el("p", { className: "wide", textContent: String(value) })];
  }
  if (typeof value === "boolean") {
    const input = el("input", { type: "checkbox", id: `field-${id}`, checked: value });
    inputs.set(id, input);
    return [el("label", { className: "wide" }, input, label)];
  }
  let input: Input;
  if (field.options.length > 0) {
    input = el("select", {}, ...field.options.map((o, i) => el("option", { value: String(i), textContent: o })));
    input.value = String(value);
  } else if (field.max !== null) {
    input = el("input", { type: "number", min: "1", max: String(field.max), required: true, value: String(value) });
  } else {
    input = el("input", { type: "text", spellcheck: false, required: id === "original", value: String(value) });
  }
  input.id = `field-${id}`;
  inputs.set(id, input);
  return [el("label", { htmlFor: input.id, textContent: label }), input];
}

function valueOf(input: Input): string | number | boolean {
  if (input instanceof HTMLSelectElement) {
    return Number(input.value);
  }
  return input.type === "checkbox" ? input.checked : input.type === "number" ? Number(input.value) : input.value;
}
