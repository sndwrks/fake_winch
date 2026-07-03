import type { ReactNode } from 'react';
import styles from './Header.module.css';

export interface HeaderProps {
  // Brand/logo area, pinned left. Kept as a slot (not built internally) so the
  // app owns its branding; the kit takes no router/asset dependency.
  brand: ReactNode;
  // Right-aligned actions (e.g. theme toggle + user menu).
  actions?: ReactNode;
}

// Full-width top bar: brand left, actions right. Pairs with AppShell's `header`
// slot — it spans both the sidebar and main columns.
export function Header({ brand, actions }: HeaderProps) {
  return (
    <header className={styles.header}>
      <div className={styles.brand}>{brand}</div>
      {actions !== undefined ? <div className={styles.actions}>{actions}</div> : null}
    </header>
  );
}
