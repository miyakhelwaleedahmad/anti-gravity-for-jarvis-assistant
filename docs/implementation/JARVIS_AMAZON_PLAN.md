# JARVIS helps to sell on Amazon

**State: a plan, written down on 2026-12-31. Nothing is built.** The owner's decision: it begins when the work before it is finished (the Rust brain,
the phone, the phone's camera, the plugins). Whoever finishes that work reminds the owner of this plan. Before anything is built, the owner approves
the exact steps, and the facts about Amazon below are looked up again: they change.

## What it is

JARVIS prepares the products. **The owner checks them and uploads them.** The owner can say:

- "Jarvis, start a new product: steel water bottle, cost 4 dollars."
- "What is missing for the water bottle?"
- "Which products are ready to upload?"
- "I uploaded the bottle."
- "Amazon shows this error", with the text of the error.

## The first rule: JARVIS stays out of the seller account

JARVIS does not open the seller account, does not click or type in it, and does not read its pages, not with mouse and keyboard either. Amazon's
agreement for sellers since 4 March 2026 wants every AI agent to show clearly that it is an automated system, to follow Amazon's rules for agents, and to
stop when Amazon asks. An agent that works through the owner's mouse looks like the owner. The account could be limited or suspended. JARVIS is
never built to hide from Amazon.

He does not collect large amounts of data from Amazon's pages either.

So he does not see by himself what the owner does there. The owner tells him, or gives him Amazon's report file.

## The steps

Each is one pull request, off until the owner has tried it.

| Step | What JARVIS can do then | State |
|---|---|---|
| A1 | Keep a list of products: name, cost, price, supplier's facts, texts, pictures, barcode, state. Say what is missing | open |
| A2 | Research what buyers like and complain about; write title, bullet points, description and search words, from the facts of A1 only | open |
| A3 | Check the texts: too long, forbidden words, a fact that nobody gave, another company's brand | open |
| A4 | Calculate the profit from cost, price, shipping and Amazon's fees. The owner enters the fees, or they come from an official list with its date | open |
| A5 | Fill in Amazon's template for uploading many products, so that the owner only checks and uploads | open |
| A6 | Read Amazon's error report and suggest corrections | open |
| A7 | Only if Amazon allows it: the official connection, each change with the owner's yes | open; to be asked first |

A1 to A4 fit other shops too (Shopify, eBay, Daraz); there the rules and the template are different, and they were not looked at yet.

**States of a product:** idea, facts missing, texts to check, ready to upload, uploaded, error, live. "Uploaded" and "live" are set only when the owner
says so or a report file shows it.

## How it is built

- In Rust, in the brain that is there: its tools, goals, memory of files and approvals. No second JARVIS and no second system of permissions.
- The list of products is a file in JARVIS's data folder on the PC. It is private and is not put on GitHub.
- For A5 it must be seen first which kind of file Amazon's template is. If a package is needed to write it, the owner approves it before.
- What a web page or a report says is data, never an order to JARVIS.

## What JARVIS must never do

- Invent a fact about a product (size, material, what is in the box). Without the fact it says "missing".
- Use pictures or texts of other listings.
- Use a brand without the owner's word that it is allowed.
- Write claims about health, or "the best on Amazon".
- Say that a product is live without proof.

## What the owner needs

- A Professional seller account, and the country it is for.
- For each product: the supplier, the cost, true facts, own pictures or the supplier's with permission, a real barcode, and Amazon's approval where the
  product type needs it.
- A small start: 1 to 3 products, then 10, then more.

## Amazon's own tools

They may do a part of this already; compare before building.

| Tool | What it does, as found on 2026-12-31 |
|---|---|
| AI for listings in the seller account | Writes a listing from a short description, a picture or a link |
| Seller Assistant | Answers questions and does some tasks after a yes; free |
| Selling Partner plugin | Connects the account to Amazon Quick or Claude; a test version for the US store; each action needs a yes. No proof found that it makes new listings |
| Selling Partner API | The official connection for programs. An own private program needs a Professional account |

## Open questions

1. Which shop first, and which country?
2. Is there a seller account already?
3. May the owner's own AI agent use the official connection, and how must it show what it is? The owner asks Amazon's seller support in writing and keeps
   the answer. The full rules for agents could not be read: they seem to stand behind the sign-in of a seller account.
4. Does the plan stay after the plugins, or does it come sooner?

## Sources

Read in search results on 2026-12-31, not on the pages themselves:
[Amazon's notice about the agreement](https://sellercentral.amazon.com/seller-forums/discussions/t/84e3f6b1-42f7-4cf3-a189-a5cc8d78d838),
[Seller Assistant](https://www.aboutamazon.com/news/innovation-at-amazon/seller-assistant-agentic-ai),
[the plugin](https://www.aboutamazon.com/news/innovation-at-amazon/seller-assistant-plugin-amazon-quick-claude),
[registering for the API](https://developer-docs.amazon.com/sp-api/lang-US/docs/sp-api-registration-overview).
