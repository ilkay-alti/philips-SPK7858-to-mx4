import { ActionsRingOverlay } from "./components/ActionsRing";
import { SettingsDashboard } from "./components/SettingsDashboard";

export default function App() {
  if (window.location.hash === "#ring") {
    return <ActionsRingOverlay />;
  }

  return <SettingsDashboard />;
}
