import type { ReactNode } from 'react';
import { CircleAlert, Info } from 'lucide-react';
import { Alert, AlertDescription } from '@/components/ui/alert';

export function StatusAlert({ children, warning = false, className }: {
  children: ReactNode;
  warning?: boolean;
  className?: string;
}) {
  const Icon = warning ? CircleAlert : Info;
  return <Alert variant={warning ? 'destructive' : 'default'}
    role={warning ? 'alert' : 'status'} className={className}>
    <Icon aria-hidden="true" /><AlertDescription>{children}</AlertDescription>
  </Alert>;
}
