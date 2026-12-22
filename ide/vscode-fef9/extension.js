"use strict";

const vscode = require("vscode");

let client = null;

function getConfig() {
    const cfg = vscode.workspace.getConfiguration("fef9");
    return {
        serverPath: cfg.get("serverPath", "fef9c"),
        effectInlayHints: cfg.get("effectInlayHints", true),
    };
}

function startClient() {
    let LanguageClient;
    let TransportKind;
    try {
        ({ LanguageClient, TransportKind } = require("vscode-languageclient/node"));
    } catch (_err) {
        return null;
    }
    const { serverPath, effectInlayHints } = getConfig();
    const args = ["lsp"];
    if (effectInlayHints) {
        args.push("--effect-inlay-hints");
    }
    const serverOptions = {
        command: serverPath,
        args,
        transport: TransportKind.stdio,
    };
    const clientOptions = {
        documentSelector: [{ scheme: "file", language: "fef9" }],
        synchronize: {
            fileEvents: vscode.workspace.createFileSystemWatcher("**/*.fef9"),
        },
    };
    client = new LanguageClient("fef9-lsp", "FEF9 Language Server", serverOptions, clientOptions);
    client.start();
    return client;
}

function runTerminalCmd(title, args) {
    const { serverPath } = getConfig();
    const term = vscode.window.createTerminal({ name: title });
    term.show(true);
    term.sendText(`${serverPath} ${args.join(" ")}`);
}

function activeFile() {
    const editor = vscode.window.activeTextEditor;
    return editor ? editor.document.fileName : null;
}

function activate(context) {
    startClient();

    context.subscriptions.push(
        vscode.commands.registerCommand("fef9.check", () => {
            const file = activeFile();
            if (file) runTerminalCmd("FEF9 Check", ["check", `"${file}"`]);
        }),
        vscode.commands.registerCommand("fef9.testUb", () => {
            const file = activeFile();
            if (file) runTerminalCmd("FEF9 Test (UB)", ["test", `"${file}"`, "--check-ub"]);
        }),
        vscode.commands.registerCommand("fef9.buildRelease", () => {
            const file = activeFile();
            if (file) runTerminalCmd("FEF9 Build", ["build", `"${file}"`, "--release"]);
        }),
        vscode.commands.registerCommand("fef9.restartServer", async () => {
            if (client) {
                await client.stop();
                client = null;
            }
            startClient();
            vscode.window.showInformationMessage("FEF9 Language Server restarted.");
        }),
        vscode.tasks.registerTaskProvider("fef9", {
            provideTasks() {
                const { serverPath } = getConfig();
                const file = activeFile() || "${file}";
                const defs = [
                    { label: "fef9: check", args: ["check", file] },
                    { label: "fef9: lint", args: ["lint", file] },
                    { label: "fef9: test --check-ub", args: ["test", file, "--check-ub"] },
                    { label: "fef9: build --release", args: ["build", file, "--release"] },
                ];
                return defs.map((d) => {
                    const exec = new vscode.ProcessExecution(serverPath, d.args);
                    const task = new vscode.Task(
                        { type: "fef9", command: d.args[0], file },
                        vscode.TaskScope.Workspace,
                        d.label,
                        "fef9",
                        exec,
                        "$fef9c"
                    );
                    return task;
                });
            },
            resolveTask(_task) {
                return undefined;
            },
        })
    );
}

function deactivate() {
    if (!client) {
        return undefined;
    }
    return client.stop();
}

module.exports = { activate, deactivate };
