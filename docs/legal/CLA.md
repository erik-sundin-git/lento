<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!--
DRAFT for the owner to edit (M6-09c, 2026-12-17). Not legal advice: have a lawyer read it
before the repository goes public. Placeholders are in [BRACKETS]. Notes for the owner are
in HTML comments like this one and should be deleted before publishing.

Design choices in this draft (change any of them):
- A licence grant, not a copyright assignment: contributors keep their copyright. That is
  enough for app-store builds and is friendlier to contributors than assignment.
- The grant allows licensing contributions under other terms, including proprietary ones
  (PLAN.md M8: paid mobile app; App Store terms conflict with the GPL).
- In return, section 5 promises the contribution stays available under the GPL in the free
  desktop edition. This "fairness" clause is optional, but it makes the CLA much easier to
  accept for open-source contributors. Delete it if you do not want to make that promise.
- One text for individuals; a contributor who works for an employer confirms permission
  (section 6.2). A separate entity CLA can come later if a company wants to contribute.
- Signing: a CLA bot comment on the pull request (e.g. CLA Assistant). Choosing and installing
  the bot is a CI/GitHub decision for the owner.
-->

# Lento Contributor Licence Agreement

Version [1.0-draft], [DATE]

Thank you for contributing to Lento. This agreement lets the maintainer accept your work and
keep Lento's licensing options open. Please read it before you sign. You keep the copyright in
your contribution.

## 1. Who is who

- **"Maintainer"** means [FULL LEGAL NAME], [COUNTRY], the person who runs the Lento project, and
  anyone the Maintainer transfers the Lento project to under section 9.
- **"You"** means the person who signs this agreement.
- **"Contribution"** means any work You submit to the Maintainer for inclusion in Lento, for
  example code, documentation, translations, artwork, test data or other material, through a
  pull request, a patch, an issue, or any other channel the project uses. It covers the
  Contribution as You submitted it and as You later change it in the same submission.
- **"Lento"** means the software project published at [REPOSITORY URL] and any software the
  Maintainer derives from it, including versions for other platforms.

## 2. Copyright licence

You grant the Maintainer, and anyone who receives software from the Maintainer, a perpetual,
worldwide, non-exclusive, free of charge, royalty-free and irrevocable licence to use, copy,
modify, adapt, translate, publicly display, publicly perform, distribute and sublicense Your
Contribution and works based on it.

This includes the right to license Your Contribution, and works that include it, under any
licence terms the Maintainer chooses, including the GNU General Public License, other open-source
licences, and proprietary terms (for example for distribution through app stores).

## 3. Patent licence

You grant the Maintainer, and anyone who receives software from the Maintainer, a perpetual,
worldwide, non-exclusive, free of charge, royalty-free and irrevocable patent licence to make,
have made, use, sell, offer for sale, import and otherwise transfer Your Contribution and works
that include it. This licence covers only the patent claims You can license that Your
Contribution infringes, alone or combined with Lento as it was when You submitted it.

If You or anyone acting for You starts a patent lawsuit claiming that Lento or a Contribution
infringes a patent, the patent licences granted to You under this agreement end on the date
the lawsuit is filed.

## 4. You keep your rights

Except for the licences in sections 2 and 3, You keep all rights, title and interest in Your
Contribution. You may use it for any other purpose, including in other projects and under other
licences.

## 5. The free edition stays free

<!-- Optional fairness clause; see the note at the top. -->
The Maintainer promises that, as long as the Maintainer publishes a desktop edition of Lento,
every Contribution accepted into it stays available as source code under the GNU General Public
License version 3 or any later version (GPL-3.0-or-later) in that edition. This promise does not
stop the Maintainer from also licensing a Contribution under other terms (section 2).

## 6. What You confirm

6.1. Each Contribution is Your original work, or You have the right to submit it under this
agreement. Where a Contribution includes third-party material, You say so in the submission,
name its source and licence, and the licence allows its use in Lento.

6.2. If an employer or anyone else may have rights in Your Contribution (for example because You
made it as part of Your job), You have their permission to sign this agreement and to submit
the Contribution, or they have waived those rights.

6.3. **Clean room.** Lento is an independent work. You did not make Your Contribution by copying,
decompiling, disassembling or otherwise reverse engineering another program, and it contains no
code, user-interface art, icons or text taken from another program whose licence does not allow
it. You followed the project's clean-room rules in CONTRIBUTING.md.

6.4. Audio, images and other data in Your Contribution are licensed CC0, public domain, CC-BY or
CC-BY-SA, or are generated by code, as CONTRIBUTING.md describes.

6.5. You will tell the Maintainer if You learn that any of these statements is no longer true.

## 7. Moral rights

Where the law allows, You waive, or agree not to assert, any moral rights in Your Contribution
that would prevent the uses allowed in sections 2 and 3, such as the right to object to changes.
Where the law does not allow this, You agree to exercise those rights only in a way that is
consistent with this agreement. The project credits contributors in its version history.

## 8. No obligation and no warranty

The Maintainer does not have to use or include any Contribution.

Unless required by law or agreed in writing, You provide Your Contribution "as is", without
warranties or conditions of any kind, including warranties of title, non-infringement,
merchantability or fitness for a particular purpose. You have no duty to support Your
Contribution.

## 9. Transfer

The Maintainer may transfer this agreement, together with the Lento project, to another person
or a legal entity (for example a company or foundation the Maintainer sets up for Lento). The
promise in section 5 binds whoever receives the transfer.

## 10. Applicable law

<!-- Pick the owner's jurisdiction. -->
This agreement is governed by the laws of [COUNTRY], without regard to its conflict-of-law
rules. If a court finds part of this agreement unenforceable, the rest stays in force, and the
unenforceable part is applied as far as the law allows.

## 11. How to sign

You sign this agreement by posting this comment on Your first pull request, while signed in to
the account that submits it:

> I have read the Lento Contributor Licence Agreement [version] and I agree to it.

The agreement then covers all Your Contributions to Lento, past and future, until You tell the
Maintainer in writing that it no longer covers new Contributions. Contributions submitted before
that notice stay covered.
