import { useState } from "react";
import type { IngestPreview } from "./bindings";
import { useLang } from "./lib/i18n";
import { Closing } from "./parts/Closing";
import { Incoming } from "./parts/Incoming";
import { UpdateStatus } from "./parts/Update";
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
  return <><Screen place={place} go={go} /><Incoming go={go} /><Closing /><UpdateStatus shelf={place.at === "library"} /></>;
}

function Screen({ place, go }: { place: Place; go: (p: Place) => void }) {
  switch (place.at) {
    case "library": return <Library go={go} />;
    case "import": return <Import key={place.preview.previewId} preview={place.preview} go={go} />;
    case "setup": return <Setup back={() => go(place.back)} />;
    case "book": return <Book key={place.id} id={place.id} go={go} />;
  }
}
