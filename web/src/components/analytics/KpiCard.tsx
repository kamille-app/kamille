/**
 * KPI Card component for analytics overview
 */

import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";

type KpiCardProps = {
  title: string;
  value: string | number;
  subtitle?: string;
  className?: string;
};

export function KpiCard({ title, value, subtitle, className }: KpiCardProps) {
  return (
    <Card className={className} tone="hero">
      <CardHeader className="pb-2">
        <CardTitle className="font-medium text-muted-foreground text-sm">
          {title}
        </CardTitle>
      </CardHeader>
      <CardContent>
        <div className="metric font-semibold text-2xl tracking-tight sm:text-3xl xl:text-2xl 2xl:text-3xl">
          {value}
        </div>
        {subtitle && (
          <div className="mt-1 text-muted-foreground text-xs">{subtitle}</div>
        )}
      </CardContent>
    </Card>
  );
}
