import { useState } from "react";
import type { IngestPreview } from "./bindings";
import { useLang } from "./lib/i18n";
import { Book } from "./screens/Book";
import { Import } from "./screens/Import";
import { Library } from "./screens/Library";
import { Setup } from "./screens/Setup";

export type Place =
  | { at: "library" }
  | { at: "import"; preview: IngestPreview }
  | { at: "setup"; back: Place }
  | { at: "book"; id: string };

export function App() {
  useLang();
  const [place, go] = useState<Place>({ at: "library" });
  switch (place.at) {
    case "library": return <Library go={go} />;
    case "import": return <Import preview={place.preview} go={go} />;
    case "setup": return <Setup back={() => go(place.back)} />;
    case "book": return <Book key={place.id} id={place.id} go={go} />;
  }
}
