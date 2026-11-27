import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { PGlite } from "@electric-sql/pglite";
import { expect, test } from "bun:test";
import { drizzle } from "drizzle-orm/pglite";
import { createAccountDirectory } from "../directory";

test("migrating verified identifiers preserves logins and requires an explicit primary for ambiguous contacts", async () => {
  const database = new PGlite();
  const migration = (name: string) => readFile(resolve(import.meta.dirname, `../../../../../package/adaptor-account/drizzle/${name}.sql`), "utf8");
  try {
    await database.exec(await migration("0000_account"));
    await database.exec(`INSERT INTO identity.account(id,status,created_at) VALUES ('zero','active',1),('single','active',1),('multiple','active',1);
      INSERT INTO identity.identifier(id,account_id,kind,value,verified_at,recovery_eligible,revoked_at) VALUES
      ('revoked','zero','email','old@example.test',1,false,1),
      ('one','single','email','one@example.test',1,true,NULL),
      ('left','multiple','phone','+2250700000011',1,true,NULL),
      ('right','multiple','phone','+2250700000022',1,true,NULL),
      ('mail','multiple','email','active@example.test',1,true,NULL)`);
    await database.exec(await migration("0004_messaging_primary"));
    const directory = createAccountDirectory(async () => ({ db: drizzle(database) }));
    expect((await directory.resolveBySubjectId("zero"))?.email).toBeUndefined();
    expect((await directory.resolveBySubjectId("single"))?.email).toBe("one@example.test");
    const multiple = await directory.resolveBySubjectId("multiple");
    expect(multiple?.phone).toBeUndefined();
    expect(multiple?.email).toBe("active@example.test");
    for (const phone of ["+2250700000011", "+2250700000022"])
      expect(await directory.lookupByContact("phone", phone)).toEqual({ exists: true, id: "multiple" });
    await database.exec("UPDATE identity.identifier SET messaging_primary=true WHERE id='right'");
    expect((await directory.resolveBySubjectId("multiple"))?.phone).toBe("+2250700000022");
    await expect(database.exec("UPDATE identity.identifier SET messaging_primary=true WHERE id='left'")).rejects.toThrow();
  }
  finally { await database.close(); }
});
