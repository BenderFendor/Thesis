import { z } from "zod";

const OffsetDateSchema = z.string().datetime({ offset: true });
const AtlasDateSchema = z.string().transform((value, context) => {
  const offsetDate = OffsetDateSchema.safeParse(value);
  if (offsetDate.success) {
    return offsetDate.data;
  }

  // PostgreSQL stores UTC datetimes without tzinfo in this project. FastAPI
  // Serializes those values as ISO strings without an offset, so restore the
  // UTC marker at the API boundary instead of rejecting the whole graph.
  const utcCandidate = `${value}Z`,
    utcDate = OffsetDateSchema.safeParse(utcCandidate);
  if (utcDate.success) {
    return utcDate.data;
  }

  context.addIssue({ code: z.ZodIssueCode.custom, message: "Invalid datetime" });
  return z.NEVER;
});
const NullableDateSchema = AtlasDateSchema.nullable().optional();

export { AtlasDateSchema, NullableDateSchema };
