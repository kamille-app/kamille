import { ClientOnly } from "@/lib/analytics/client-only";
import { AnalyticsComparisonChart } from "@/components/analytics/charts/comparison-chart";
import { nutritionKcalChart } from "@/components/nutrition/kcal-charts";
import { nutritionWeightChart } from "@/components/nutrition/weight-charts";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import type { StrategyResponse } from "@/components/nutrition/types";

export function NutritionCharts({ strategy }: { strategy: StrategyResponse }) {
  const weights = nutritionWeightChart(strategy.weights, strategy.weightUnit);
  const points = strategy.expenditure?.points ?? [];
  const kcal = nutritionKcalChart(points);

  return (
    <div className="grid gap-4">
      <Card>
        <CardHeader>
          <CardTitle className="text-base">Scale vs trend weight</CardTitle>
        </CardHeader>
        <CardContent>
          {weights.scale.length === 0 ? (
            <p className="text-muted-foreground text-sm">
              Log a weigh-in to see your trend.
            </p>
          ) : (
            <ClientOnly>
              <AnalyticsComparisonChart
                ariaLabel="Scale and trend weight"
                baseline={{ label: "Trend weight", rows: weights.trend }}
                overlay={{ label: "Scale weight", rows: weights.scale }}
                unit={strategy.weightUnit}
                xValues={weights.dates}
                yDecimals={1}
                yDomain={weights.yDomain}
              />
            </ClientOnly>
          )}
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">
            Expenditure and daily intake
          </CardTitle>
        </CardHeader>
        <CardContent>
          {points.length === 0 ? (
            <p className="text-muted-foreground text-sm">
              Expenditure appears after you start logging.
            </p>
          ) : (
            <ClientOnly>
              <AnalyticsComparisonChart
                ariaLabel="Expenditure and daily intake"
                baseline={{ label: "Expenditure", rows: kcal.expenditure }}
                overlay={{ label: "Intake", rows: kcal.intake }}
                unit="kcal"
                xValues={kcal.dates}
                yDomain={kcal.yDomain}
              />
            </ClientOnly>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
