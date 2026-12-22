import { createContext, useContext } from "react";
import type { Command, Library, PlayerState } from "./api";

export type App = {
  player: PlayerState;
  library: Library;
  /** Lower-cased search text. */
  query: string;
  run: (command: Command) => void;
};

export const AppContext = createContext<App>(null!);
export const useApp = () => useContext(AppContext);
