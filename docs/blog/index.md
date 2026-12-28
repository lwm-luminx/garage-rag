---
layout: default
title: Garage Blog
description: Notes on local search, data integrity, and building Garage RAG.
---

# Garage Blog

{% for post in site.posts %}
## [{{ post.title }}]({{ post.url | relative_url }})

{{ post.date | date: "%B %-d, %Y" }}

{{ post.description }}
{% endfor %}
