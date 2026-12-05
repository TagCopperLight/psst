import { useRef, useState } from "preact/hooks";

import { sources } from "./state";
import { Picker } from "./ui";

export function SourcePicker({ value, onChange, options }: { value: string; onChange: (source: string) => unknown; options?: string[] }) {
  const names = new Set(options ?? sources.value);
  if (value) names.add(value);
  return <Picker label="Source" options={[["", "Every source"], ...[...names].sort().map((name): [string, string] => [name, name])]} value={value} onChange={onChange} />;
}

export function Search({ label, value, onSearch }: { label: string; value: string; onSearch: (text: string) => unknown }) {
  const [text, setText] = useState(value);
  const typing = useRef<number>(undefined);
  return (
    <input
      type="search"
      placeholder={label}
      aria-label={label}
      value={text}
      onInput={(event) => {
        const typed = event.currentTarget.value;
        setText(typed);
        clearTimeout(typing.current);
        typing.current = setTimeout(() => onSearch(typed.trim()), 250);
      }}
    />
  );
}
