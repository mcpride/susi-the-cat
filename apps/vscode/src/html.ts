import * as vscode from "vscode";

/** Page of a webview: the styles `media/<name>.css` (the last one is its own) and `dist/<name>.js`, which builds the content. */
export function webviewHtml(webview: vscode.Webview, extension: vscode.Uri, title: string, ...styles: [...string[], string]): string {
  const uri = (...path: string[]) => webview.asWebviewUri(vscode.Uri.joinPath(extension, ...path)).toString();
  const name = styles.at(-1);
  const nonce = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
  const policy = `default-src 'none'; img-src data:; style-src ${webview.cspSource} 'unsafe-inline'; script-src 'nonce-${nonce}'`;
  return `<!DOCTYPE html>
<html lang="${vscode.env.language.replace(/[^\w-]/g, "")}">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${policy}">
<meta name="viewport" content="width=device-width, initial-scale=1">
${styles.map((s) => `<link rel="stylesheet" href="${uri("media", `${s}.css`)}">`).join("\n")}
<title>${title}</title>
</head>
<body><script nonce="${nonce}" src="${uri("dist", `${name}.js`)}"></script></body>
</html>`;
}

export function webviewOptions(extension: vscode.Uri): vscode.WebviewOptions {
  return { enableScripts: true, localResourceRoots: [vscode.Uri.joinPath(extension, "media"), vscode.Uri.joinPath(extension, "dist")] };
}
