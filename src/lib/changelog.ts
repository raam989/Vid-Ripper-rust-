// The What's new list, newest first. Old entries come from the Python version (changelog.json,
// translated with t()); new entries go here, at the top.
import old from "./changelog.json";

export interface Release { version: string; items: string[] }

export const CHANGELOG: Release[] = [
  {
    version: "6.1",
    items: [
      "Hibajavítások, optimalizálások, biztonsági frissítések.",
      "Új funkció: Videók összefűzése. Mostantól lehetőség van letöltéskor és letöltés után is összefűzni több videót.",
      "Mostantól a gépen lévő videó és zene fájlok is külön hozzáadhatóak a Könyvtárhoz.",
      "A Könyvtárban szereplő, de hiányzó fájlok mostantól javíthatóak, manuális és automatikus lehetőséggel megkereshetjük a fájlokat.",
      "A letöltési oldalon mostantól könnyebb egyszerre több letöltést indítani.",
    ],
  },
  {
    version: "6.0",
    items: [
      "Átállás Rust-ra: szebb, jobb és gyorsabb app, a legtöbb korábbi funkció elérhető.",
      "Új funkciók: több testreszabhatósági lehetőség, videók letöltés nélküli online megtekintése (reklámok nélkül!), appon belüli értesítés ha friss kiadás érhető el",
    ],
  },
  ...(old as Release[]),
];
