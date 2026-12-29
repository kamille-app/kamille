import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";

export function ChartAreaInteractive() {
  return (
    <Card>
      <CardHeader>
        <CardTitle>Overview</CardTitle>
        <CardDescription>Your analytics overview</CardDescription>
      </CardHeader>
      <CardContent>
        <div className="flex h-[300px] items-center justify-center text-muted-foreground">
          Chart visualization will appear here
        </div>
      </CardContent>
    </Card>
  );
}
