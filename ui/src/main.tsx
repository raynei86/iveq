import { QueryClientProvider } from "@tanstack/react-query";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { client, start } from "./lib/state";
import { selfTest } from "./selftest";
import "./style.css";

start();
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><App /></QueryClientProvider>);
void selfTest();
