type Kind = "same" | "add" | "del" | "note";

interface Line {
  kind: Kind;
  text: string;
  old?: number;
  new?: number;
}

interface Hunk {
  start: number;
  context: string;
  lines: Line[];
}

interface File {
  path?: string;
  meta: string[];
  hunks: Hunk[];
}

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$/;
const SIGNS: Record<Kind, string> = { same: "", add: "+", del: "−", note: "" };

const pathOf = (header: string) => header.slice(4).split("\t")[0].replace(/^[ab]\//, "");

function parse(text: string): File[] {
  const files: File[] = [];
  let file: File | undefined;
  let hunk: Hunk | undefined;
  let meta: string[] = [];
  let [old, next, oldLeft, newLeft] = [0, 0, 0, 0];
  const lines = text.replace(/\n$/, "").split("\n");
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index];
    if (hunk && line.startsWith("\\")) {
      hunk.lines.push({ kind: "note", text: line.slice(2) });
    } else if (hunk && (oldLeft > 0 || newLeft > 0)) {
      if (line.startsWith("+")) {
        hunk.lines.push({ kind: "add", text: line.slice(1), new: next++ });
        newLeft--;
      } else if (line.startsWith("-")) {
        hunk.lines.push({ kind: "del", text: line.slice(1), old: old++ });
        oldLeft--;
      } else {
        hunk.lines.push({ kind: "same", text: line.slice(1), old: old++, new: next++ });
        oldLeft--;
        newLeft--;
      }
    } else if (line.startsWith("--- ") && lines[index + 1]?.startsWith("+++ ")) {
      const after = pathOf(lines[index + 1]);
      file = { path: after === "/dev/null" ? pathOf(line) : after, meta, hunks: [] };
      files.push(file);
      [meta, hunk] = [[], undefined];
      index++;
    } else if (HUNK.test(line)) {
      const [, from, fromLength, to, toLength, context] = HUNK.exec(line)!;
      if (!file) files.push((file = { meta, hunks: [] }));
      meta = [];
      [old, next, oldLeft, newLeft] = [Number(from), Number(to), Number(fromLength ?? 1), Number(toLength ?? 1)];
      hunk = { start: next, context, lines: [] };
      file.hunks.push(hunk);
    } else {
      [hunk, file] = [undefined, undefined];
      meta.push(line);
    }
  }
  if (meta.length) files.push({ meta, hunks: [] });
  return files;
}

const count = (file: File, kind: Kind) => file.hunks.reduce((sum, hunk) => sum + hunk.lines.filter((line) => line.kind === kind).length, 0);

export function Diff({ text }: { text: string }) {
  return (
    <div class="diff">
      {parse(text).map((file) => (
        <div class="diff-file">
          {file.path && (
            <p class="diff-head">
              <span class="diff-path">{file.path}</span>
              <span class="diff-add">+{count(file, "add")}</span>
              <span class="diff-del">−{count(file, "del")}</span>
            </p>
          )}
          {file.meta.map((line) => (
            <p class="diff-meta">{line}</p>
          ))}
          {file.hunks.map((hunk) => (
            <>
              <p class="diff-hunk">
                line {hunk.start}
                {hunk.context && <span> · {hunk.context}</span>}
              </p>
              {hunk.lines.map((line) => (
                <p class={`diff-line ${line.kind}`}>
                  <span class="diff-number">{line.old}</span>
                  <span class="diff-number">{line.new}</span>
                  <span class="diff-sign">{SIGNS[line.kind]}</span>
                  <span class="diff-text">{line.text}</span>
                </p>
              ))}
            </>
          ))}
        </div>
      ))}
    </div>
  );
}
