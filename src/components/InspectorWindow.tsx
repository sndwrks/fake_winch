import { ThemeProvider } from "../ui/theme.tsx";
import { PacketInspector } from "./PacketInspector.tsx";
import styles from "./InspectorWindow.module.css";

/** Root of the standalone "inspector" window (branched on in main.tsx). */
export function InspectorWindow() {
  return (
    <ThemeProvider>
      <div className={styles.window}>
        <PacketInspector />
      </div>
    </ThemeProvider>
  );
}
