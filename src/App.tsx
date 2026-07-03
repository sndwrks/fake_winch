import { Header } from "./ui/components/Header.tsx";
import { Input } from "./ui/components/Input.tsx";
import { Label } from "./ui/components/Label.tsx";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "./ui/components/Select.tsx";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "./ui/components/Tabs.tsx";
import { ThemeProvider, ThemeToggle } from "./ui/theme.tsx";
import { ClientView } from "./components/ClientView.tsx";
import { ServerView } from "./components/ServerView.tsx";
import { useSettings } from "./hooks/useSettings.ts";
import { PSN_ADDRESS } from "./types.ts";
import logoUrl from "./assets/sndwrks-logo.svg";
import styles from "./App.module.css";

const DEFAULT_INTERFACE = "__default__";

function TransportSettings() {
  const { settings, interfaces, setDataRate, setInterface } = useSettings();
  if (!settings) return null;
  return (
    <div className={styles.transport} title="Applies on next start">
      <Label htmlFor="data-rate">Hz</Label>
      <Input
        id="data-rate"
        type="number"
        min="1"
        max="250"
        step="1"
        className={styles.rate}
        value={settings.dataRateHz}
        onChange={(e) => {
          const v = e.target.valueAsNumber;
          if (!Number.isNaN(v) && v >= 1 && v <= 250) setDataRate(v);
        }}
      />
      <Select
        value={settings.interfaceIp ?? DEFAULT_INTERFACE}
        onValueChange={(v) => setInterface(v === DEFAULT_INTERFACE ? null : v)}
      >
        <SelectTrigger aria-label="Network interface" className={styles.iface}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={DEFAULT_INTERFACE}>default interface</SelectItem>
          {interfaces.map((iface) => (
            <SelectItem key={iface.ip} value={iface.ip}>
              {iface.name} ({iface.ip})
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  );
}

export default function App() {
  return (
    <ThemeProvider>
      <div className={styles.app}>
        <Header
          brand={
            <span className={styles.brand}>
              <img src={logoUrl} alt="sndwrks" className={styles.logo} />
              fake_winch
            </span>
          }
          actions={
            <div className={styles.actions}>
              <code className={styles.address}>{PSN_ADDRESS}</code>
              <ThemeToggle aria-label="Toggle theme" />
            </div>
          }
        />
        <Tabs defaultValue="server" className={styles.tabs}>
          <div className={styles.tabsRow}>
            <TabsList aria-label="Mode">
              <TabsTrigger value="server">Server</TabsTrigger>
              <TabsTrigger value="client">Client</TabsTrigger>
            </TabsList>
            <TransportSettings />
          </div>
          {/* forceMount keeps both views alive so plot/canvas state survives
              tab switches; the [hidden] guard in App.module.css does the hiding. */}
          <TabsContent value="server" forceMount className={styles.panel}>
            <ServerView />
          </TabsContent>
          <TabsContent value="client" forceMount className={styles.panel}>
            <ClientView />
          </TabsContent>
        </Tabs>
      </div>
    </ThemeProvider>
  );
}
