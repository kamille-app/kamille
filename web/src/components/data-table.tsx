import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";

type DataTableProps = {
  data: Record<string, unknown>[];
};

export function DataTable({ data }: DataTableProps) {
  return (
    <div>
      <Card>
        <CardHeader>
          <CardTitle>Recent Activity</CardTitle>
          <CardDescription>A list of your recent activity.</CardDescription>
        </CardHeader>
        <CardContent>
          <Table>
            <TableHeader>
              <TableRow>
                {data.length > 0 &&
                  Object.keys(data[0]).map((key) => (
                    <TableHead className="capitalize" key={key}>
                      {key}
                    </TableHead>
                  ))}
              </TableRow>
            </TableHeader>
            <TableBody>
              {data.length > 0 ? (
                data.map((row, index) => {
                  // Create a stable key from row values since we don't have an ID
                  const rowKey =
                    JSON.stringify(Object.values(row)).slice(0, 50) + index;
                  return (
                    <TableRow key={rowKey}>
                      {Object.values(row).map((value, cellIndex) => (
                        <TableCell key={`${rowKey}-${cellIndex}`}>
                          {String(value)}
                        </TableCell>
                      ))}
                    </TableRow>
                  );
                })
              ) : (
                <TableRow>
                  <TableCell className="h-24 text-center" colSpan={100}>
                    No results.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </CardContent>
      </Card>
    </div>
  );
}
