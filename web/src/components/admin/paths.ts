/** Where the admin pages are. A real build would use `/dashboard/admin`. */
export const ADMIN_PATHS = {
  overview: "/preview/admin",
  accounts: "/preview/admin/accounts",
  account: "/preview/admin/accounts/$id",
  jobs: "/preview/admin/jobs",
  reports: "/preview/admin/reports",
  system: "/preview/admin/system",
} as const;
