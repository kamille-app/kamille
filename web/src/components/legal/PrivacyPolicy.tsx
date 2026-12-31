import { ContactEmail, TermsLink } from "./LegalPage";

/**
 * The privacy policy. Every statement here must be true of the code. When
 * behaviour changes, change this text and `LEGAL_LAST_UPDATED`.
 */
export function PrivacyPolicy() {
  return (
    <>
      <p>
        Kamille is a personal dashboard for your training, food, health, tasks,
        books, films and music. This page explains what Kamille stores about
        you, who can see it, who else receives it, and how to have it deleted.
        Questions go to <ContactEmail />.
      </p>

      <h2>The short version</h2>
      <ul>
        <li>
          We store what you put into Kamille, and what you ask it to copy from
          the services you connect.
        </li>
        <li>
          Your food log, body measurements, progress photos, Whoop data, tasks,
          and Google Calendar events are only visible to you. So are your Strava
          activities. Kamille&apos;s administrators are the exception. See{" "}
          <a href="#administrators">Administrators</a>.
        </li>
        <li>
          Workouts, books, films, recipes, and songs and totals from services
          you connect can be shared with your friends, and workouts can be made
          public. Some of these are shared with friends until you change it. See{" "}
          <a href="#who-can-see-what">Who can see what</a>.
        </li>
        <li>
          Kamille has no ads and no advertising trackers. Cloudflare counts page
          views and load times for us, without cookies and without identifying
          you.
        </li>
        <li>
          You can delete your account yourself, in Settings under Account. That
          erases your data, and your photos and other files from storage. A few
          copies stay behind. They are listed under{" "}
          <a href="#deleting-your-account">Deleting your account</a>.
        </li>
      </ul>

      <h2>What we store</h2>
      <h3>Your account</h3>
      <ul>
        <li>
          Your name, username and email address. Your password is stored only as
          a hash, never as the password itself.
        </li>
        <li>
          If you previously signed in with Google or Apple, we received your
          name, email address and profile picture from that account. We keep a
          copy of the picture. If copying a Google picture fails, it is loaded
          from Google each time instead. We do not keep the tokens that come
          with the sign-in, except one from Apple, stored encrypted. We use it
          to ask Apple to revoke access when you delete your account.
        </li>
        <li>
          For each sign-in, we store when it started and expires, and the IP
          address and browser details (user agent) it came from. We also record
          when you were last active.
        </li>
        <li>
          Which devices you have signed in on: a code (hash) for each browser,
          made from a cookie, and for the iPhone app, which is not released yet,
          made from an ID the app sends. We use it only to email you when a new
          device signs in.
        </li>
        <li>
          If you use the iPhone app, which is not released yet, and allow
          notifications: the address Apple gives your phone for them (a device
          token). It is deleted when that sign-in ends, for example when you
          sign out.
        </li>
        <li>
          Your profile picture, and your bio, location and website if you add
          them. Your time zone and your settings.
        </li>
      </ul>
      <h3>What you add</h3>
      <ul>
        <li>
          Activities and workouts, with their sets and notes. Workouts in
          progress, routines and exercises.
        </li>
        <li>
          Body measurements and progress photos. A progress photo is stored
          exactly as you send it, including any location and camera details
          inside the file. Only you and Kamille&apos;s administrators can open
          it.
        </li>
        <li>
          Any other health entries you log through an AI app you connect, with
          their time and your notes.
        </li>
        <li>
          The file name your profile picture or progress photo had when you
          uploaded it on the website. It is also part of the photo&apos;s
          address in our storage, so someone who can see your profile picture
          can find it there.
        </li>
        <li>
          Your food log, the water you log and meal photos, and the picture you
          choose or upload for a food. Your nutrition profile (sex, birth year,
          height and activity level), targets and weekly check-ins.
        </li>
        <li>
          Recipes, with their ingredients, steps, photos and the link they came
          from.
        </li>
        <li>Tasks, projects, labels, saved filters and task comments.</li>
        <li>
          Books, reading progress, ratings, reviews and private notes. Films and
          TV shows you log, rate or save. If you import from Goodreads,
          StoryGraph or Letterboxd, we keep what was imported and a short
          summary of the result. Your file and the rows we read from it are
          deleted when the import is done. If you do not finish an import, those
          rows stay longer: from Letterboxd for about a week, and from Goodreads
          or StoryGraph until the next time anyone imports from either, at least
          a day later. The name of your Letterboxd file is also kept for about a
          week.
        </li>
        <li>Friends, friend requests, likes, comments and notifications.</li>
        <li>
          People you block. Reports you send: a copy of what you or other
          signed-in people could see of the person, post or comment you report,
          the reason and your note. What an administrator does about a report is
          kept with it, with their name, the time and any note they add.
        </li>
        <li>
          The place you choose for the weather on your Dashboard, if you set
          one. We store its name and its position rounded to about 11 km, and
          the places you had before. If you use your browser&apos;s location,
          the browser sends it to our server, which rounds it before storing it.
          Other people cannot see your places.
        </li>
      </ul>

      <h2>Connected services</h2>
      <p>
        You decide which services to connect. This is what Kamille reads from
        and writes to each one. The access keys Kamille keeps for these services
        are stored encrypted.
      </p>
      <ul>
        <li>
          <strong>Strava.</strong> Reads your activities, including private
          ones, with their route maps, photos, comments and kudos. Writes
          nothing to Strava. When you disconnect, Kamille asks Strava to remove
          its access, deletes its keys, and permanently deletes every activity
          it copied from Strava, with its route, photos, comments and kudos,
          including activities you had already deleted in Kamille. The photo
          files are erased from storage shortly after, usually within an hour.
          Your activities stay on Strava. If you remove Kamille in Strava&apos;s
          own settings instead, also disconnect Strava in Kamille so the copies
          are deleted.
        </li>
        <li>
          <strong>Whoop.</strong> Reads your daily recovery, sleep, strain and
          workouts, and your height, weight and maximum heart rate. Writes
          nothing to Whoop. When you disconnect, Kamille asks Whoop to remove
          its access and deletes its keys and the recovery, sleep, strain,
          workouts and body measurements that came from Whoop.
        </li>
        <li>
          <strong>Hevy.</strong> Uses an API key you give us. Reads your
          workouts, routines, exercises and body measurements. Writes body
          measurements you log in Kamille, such as your weight, back to Hevy. It
          also sends workouts you finish in Kamille when Send workouts to Hevy
          is on, including the exercises, sets, times, notes, and whether the
          workout is only for you. When Hevy has no matching exercise, it adds
          one to your Hevy exercises with its name, type, equipment, and
          muscles. It never sends measurements that came from Whoop, workouts an
          AI app logged, or workouts from before Hevy was connected. When you
          disconnect, Kamille deletes the key and stops sending. Workouts and
          measurements already copied stay in Kamille, and workouts already sent
          stay in Hevy.
        </li>
        <li>
          <strong>Todoist.</strong> Reads and changes your tasks, projects,
          sections, labels, filters and task comments. Also reads your karma,
          goals and streaks. Changes you make in Kamille, including deleting
          things, are made in Todoist too. When you disconnect, Kamille asks
          Todoist to remove its access and deletes its keys. What was already
          copied stays in Kamille.
        </li>
        <li>
          <strong>Spotify.</strong> Reads what you played recently and from
          which playlist, your top artists and tracks, your playlists, including
          private and collaborative ones, and your Liked Songs. Writes nothing
          to Spotify. Kamille keeps Spotify data for a limited time (30 days
          unless we change that setting, and never more than 183 days), then
          deletes it automatically. When you disconnect, Kamille deletes
          everything it stored from Spotify, including the songs you shared in
          the Feed and the likes and comments on them. AI apps cannot read your
          Spotify data. To remove Kamille on Spotify&apos;s side too, remove it
          from the apps in your Spotify account.
        </li>
        <li>
          <strong>Hardcover.</strong> Reads your library: books, status,
          ratings, reviews, notes, reading dates and progress. Writes the
          changes you make in Kamille back to your Hardcover library, including
          ratings, reviews, private notes and reading dates. When you
          disconnect, Kamille asks Hardcover to remove its access and deletes
          its keys. Books already copied stay in Kamille.
        </li>
        <li>
          <strong>GitHub.</strong> Reads your commits, pull requests, reviews,
          comments and issues, including those in private repositories you give
          Kamille access to. Writes nothing to GitHub. Kamille stores your
          GitHub username, the names of the repositories, how much you did in
          each one per day, and the number, status and dates of your pull
          requests, with the titles of the newest few. It does not store code,
          commit messages or the text of comments. When you disconnect, Kamille
          asks GitHub to remove its access, and deletes its keys and the
          repositories, daily counts and pull requests it stored. The Kamille
          app stays installed on GitHub until you uninstall it there.
        </li>
        <li>
          <strong>Google Calendar.</strong> This connection is being tried out
          and is not open to every account yet. Reads the list of calendars in
          your Google account, and the events of the calendars you choose, from
          14 days back to 56 days ahead. Writes nothing to Google. Kamille
          stores each calendar&apos;s name, color, time zone and your access
          level, and each event&apos;s title, start and end, location, link,
          whether it counts as busy, whether it is confirmed, and your own reply
          to the invitation. Your main calendar&apos;s ID is your Google
          address, so Kamille stores that too. It does not store descriptions,
          guests, organizers, video call links or attachments, and it leaves out
          events you declined. Only you can see your calendars and events. They
          are not shared with friends, and AI apps cannot read them. When you
          stop syncing a calendar, Kamille deletes its events. When you
          disconnect, Kamille deletes its keys, your calendars and all their
          events. Kamille does not ask Google to remove its access, because that
          could affect a previous Google sign-in grant. To revoke access, remove
          Kamille from the third-party connections in your Google Account.
        </li>
        <li>
          <strong>Apple Health.</strong> Kamille can store what the iPhone app
          sends it from Apple Health. The app is not released yet and does not
          offer this. Data from Apple Health is kept apart from everything else
          in Kamille, and nothing in Kamille uses it. Friends and AI apps cannot
          see it. When you disconnect Apple Health or delete your account, the
          data can no longer be opened, and is erased shortly after.
        </li>
      </ul>
      <p>
        After you disconnect a service, Kamille keeps a record that it was
        connected, with the result of the latest sync, until your account is
        deleted. For Todoist and Hardcover, that record includes your user ID
        there so Kamille can tell when you connect a different account. When
        disconnection finishes, Kamille now removes your Strava, Whoop or GitHub
        user ID and your GitHub username from that record. Older disconnections
        may still include them until you delete your account. For Spotify and
        Apple Health, Kamille keeps no such record.
      </p>
      <p>
        Each service has its own privacy policy and terms for the data you keep
        there.
      </p>

      <h2>AI apps</h2>
      <p>
        In Settings, under AI connectors, you can connect apps such as Claude or
        ChatGPT. A connected app can read your username, name, friend count,
        units, time zone and whether your profile is public (not your email),
        your workouts, your Feed (including activities your friends share with
        you), body measurements, Whoop data, food log, your recipes and the
        recipes your friends share with you, Movies &amp; TV, and your tasks
        with their comments. It can also add activities, measurements, water and
        meal photos for you, add, change or delete food entries and films, add,
        change, complete and reopen tasks (also in Todoist, if you connected
        it), save recipes (from a link or from what it writes), change your own
        recipes, and log a recipe to your food log. It cannot read Strava or
        Google Calendar data. The company behind that app decides what happens
        to the data it receives.
      </p>
      <p>
        If you log other health entries through an AI app, the apps you connect
        can read them too, and change and delete them if you allowed changes.
      </p>
      <p>
        Kamille stores only a fingerprint (hash) of each connector token, not
        the token itself. A token you create in Settings stops working after 90
        days without use. You can revoke tokens and app access in Settings at
        any time.
      </p>
      <p>
        If you share activities with friends, a friend&apos;s AI app can read
        them when that friend asks about their Feed. It gets only what your
        friends see there, so not your notes, calories, lifting volume or end
        time.
      </p>

      <h2 id="who-can-see-what">Who can see what</h2>
      <ul>
        <li>
          <strong>Your profile page</strong> shows your name, username, profile
          picture and friend count to anyone, including people who are not
          signed in. Turn off &quot;Public profile picture&quot; to hide the
          picture from everyone but you. A new profile starts so that only
          friends can see your activities, and only you can see your bio,
          location and website. You can make the profile public, and then anyone
          can see your bio, location and website, and the activities you mark as
          public. Signed-in people can find you by name or username.
        </li>
        <li>
          <strong>Friends.</strong> Someone becomes your friend only when you
          both agree.
        </li>
        <li>
          <strong>Blocking.</strong> When you block someone, you stop being
          friends, and neither of you sees the other in Kamille while signed in.
          We do not tell them. Someone who is not signed in still sees what is
          public.
        </li>
        <li>
          <strong>Reports.</strong> Administrators can see who sent a report.
          Nobody else is told. If an administrator removes a comment or makes a
          post private, its author gets a notification. The post then stays
          private until an administrator lifts that.
        </li>
        <li>
          <strong>Activities</strong> have a sharing setting: public, friends or
          only you. An activity you log without choosing who can see it starts
          as friends only. So do workouts you log in Kamille and workouts from
          Hevy. Activities an AI app logs for you start as only you, unless the
          app chooses otherwise. Likes and comments are seen by everyone who can
          see the activity.
        </li>
        <li>
          <strong>Strava activities</strong> are shown only to you, whatever
          their setting.
        </li>
        <li>
          <strong>Books</strong> you add in Kamille start as only you. Books
          from Hardcover keep the privacy setting they have there.{" "}
          <strong>Films and TV</strong> follow your Movies &amp; TV sharing
          setting, which starts as only you. A shared book or film appears in
          your friends&apos; Feed.
        </li>
        <li>
          <strong>Recipes</strong> follow your recipe sharing setting, which
          starts as friends. Each recipe can be changed to only you. Recipes an
          AI app saves for you follow the same setting, unless it keeps one to
          only you.
        </li>
        <li>
          <strong>GitHub.</strong> Your friends see your totals, such as how
          many commits and reviews you made, on your profile and once a week in
          their Feed. This is on when you connect GitHub. You can turn it off on
          the Productivity page. Only you see repository names and pull request
          titles.
        </li>
        <li>
          <strong>Music.</strong> Songs you add to your public Spotify playlists
          appear in your friends&apos; Feed only if you turn that on in
          Settings, under Music sharing. Songs you like on Spotify have their
          own switch there. Until you change it, it follows the first one, so
          turning on playlists also shares the songs you like from then on.
        </li>
        <li>
          <strong>Only you</strong> can see your food log, nutrition, body
          measurements, progress photos, other health entries, Whoop data, tasks
          and Google Calendar events.
        </li>
        <li id="administrators">
          <strong>Administrators</strong> are fully trusted, and nothing you
          keep in Kamille is hidden from the people who run it: they have direct
          access to the database and file storage. Kamille&apos;s admin pages
          show each account&apos;s name, email, username, sign-up date, last
          active time, connected services, how much file storage it uses, and
          how often it used each feature, such as workouts, food and other
          health entries, tasks, books, films, recipes, comments, friend
          requests, blocks and reports. They also show every report, with who
          sent it and what was reported. Administrators can remove a reported
          comment or make a reported post private, turn features that are being
          tried out on or off for an account, and delete an account.
        </li>
      </ul>

      <h2>Emails</h2>
      <p>
        Kamille emails you to confirm your address, reset your password or
        change your email, to tell you when your password was reset, your email
        was changed or a new device signed in, and once more to confirm that
        your account was deleted. The email about a new device names the kind of
        browser and device, the time and the IP address. If someone tries to
        sign up with your address, or to change their email to it, we email you
        that you already have an account. Kamille also emails you notifications,
        such as a new comment, a friend request or a service that stopped
        syncing. These are on until you turn them off in Settings, under
        Notifications. Daily, weekly and monthly summaries are sent only if you
        turn them on. They can include your workouts, recovery, food, weight,
        tasks, books and films, and the weather at the place you set. Emails are
        sent through Cloudflare.
      </p>

      <h2>Services Kamille relies on</h2>
      <ul>
        <li>
          <strong>Railway</strong> hosts the app, its database and its
          background jobs.
        </li>
        <li>
          <strong>Wasabi</strong> stores files, such as photos you upload and
          pictures copied from other services. Your browser sends and loads many
          of them there directly, so Wasabi sees your IP address.
        </li>
        <li>
          <strong>Cloudflare</strong> sits in front of kamille.app, so all
          traffic to the site passes through it. It also delivers our emails.
          Its Web Analytics measures how the site is used: which page was opened
          and from where, how long it took to load, your country, and your
          browser, operating system and type of device. Cloudflare says that it
          uses no cookies or browser storage for this, and does not collect
          personal data.
        </li>
        <li>
          <strong>Apple.</strong> Notifications on an iPhone go through
          Apple&apos;s push service. Kamille does not send any yet. When it
          does, Apple receives the device token and what the notification says,
          such as a friend&apos;s name and the start of their comment. We leave
          out the titles of your workouts, books and films, and any numbers from
          your health data.
        </li>
        <li>
          <strong>Monitoring.</strong> Our server sends timing and error data to
          Railway, which hosts Kamille. This data records things like which page
          or API was used, how long it took and whether it failed. It does not
          include your account ID, email address, health data or anything you
          store. Our server also writes logs, which our host keeps. Logs can
          include your account ID and error details. We filter out the fields
          that hold passwords, tokens and email addresses, but the text of an
          error can still contain values from the request that failed, such as
          an email address, a token or something you entered.
        </li>
        <li>
          <strong>Lookups.</strong> When you search for food, Kamille&apos;s
          server sends your search words or barcode to USDA FoodData Central and
          Open Food Facts. Film and TV searches go to TMDB, and book searches to
          Hardcover. These requests come from our server, not your browser.
        </li>
        <li>
          <strong>Weather.</strong> If you set a place for the weather,
          Kamille&apos;s server sends its rounded position to Open-Meteo, and
          the words you type when you search for a place. It sends nothing that
          says who you are.
        </li>
        <li>
          <strong>Food pictures.</strong> To find a picture of a packaged food
          you log, Kamille&apos;s server sends the food&apos;s name, without
          amounts, or its barcode to Open Food Facts. It sends nothing else: not
          your account, email address or the rest of your log. Names that are
          plainly not a product, such as &ldquo;3 hard-boiled eggs&rdquo;, are
          not sent. Kamille keeps its own copy of the picture. When you open
          &ldquo;Choose another picture&rdquo;, your browser loads the pictures
          in that list from Open Food Facts.
        </li>
        <li>
          <strong>Recipe links.</strong> When you, or an AI app you connected,
          bring in a recipe from a link, Kamille&apos;s server fetches that page
          and its photo. The site sees a request from Kamille, not from you, and
          Kamille adds nothing about you. Because a link can carry data in
          itself, Kamille refuses links from an AI app that carry a lot of it.
        </li>
        <li>
          <strong>Images and maps.</strong> Your browser loads some pictures and
          maps directly from other services: film and TV posters from TMDB,
          music artwork from Spotify, some book covers from the site that hosts
          them, Google profile pictures that Kamille could not copy, and route
          map tiles from OpenFreeMap. Those services see your IP address and
          what was requested.
        </li>
      </ul>

      <h2>Cookies and browser storage</h2>
      <ul>
        <li>Sign-in cookies keep you signed in.</li>
        <li>
          When you connect a service, short-lived cookies check that the request
          came from you.
        </li>
        <li>
          When you sign up with an email address, a cookie shows that you
          entered the right code. It lasts 15 minutes.
        </li>
        <li>
          A cookie marks this browser as one you have signed in on, so that we
          can email you when a new one is used. It lasts a year, stays when you
          sign out, and cannot sign anyone in.
        </li>
        <li>A cookie remembers whether the sidebar is open.</li>
        <li>
          Your browser&apos;s storage keeps your theme, layout and unit choices,
          whether you have seen the install prompt, and a copy of a workout in
          progress so a reload does not lose it.
        </li>
      </ul>
      <p>Kamille sets no advertising or analytics cookies.</p>

      <h2 id="how-long">How long we keep things</h2>
      <ul>
        <li>Most data stays until you delete it or your account is deleted.</li>
        <li>
          Many things you delete, such as activities, routines, body measurement
          check-ins, food entries, tasks, books and films, are hidden and marked
          as deleted rather than erased. They stay in the database until your
          account is deleted, or, for Strava activities, until you disconnect
          Strava. Comments you delete are erased. If someone reported a comment
          before you deleted it, its text stays in the report.
        </li>
        <li>
          Profile pictures, progress photos, meal photos, recipe photos and your
          own photos of foods are erased from file storage when you remove or
          replace them, usually within an hour, unless you still use the photo
          somewhere else in Kamille. If you delete a food entry without removing
          its photo first, the photo stays with the hidden entry. A Strava photo
          removed from its activity on Strava is erased when Kamille next
          refreshes that activity, and all of them are erased when you
          disconnect Strava.
        </li>
        <li>
          A sign-in ends after 7 days without use. Its record, with the IP
          address and browser details, is deleted when you sign out. If the
          sign-in ended by itself, the record is deleted a day or two later.
        </li>
        <li>
          A device you signed in on is remembered for about a year after you
          last used it. When you change or reset your password, change your
          email or sign out everywhere else, every device but the one you are
          using is forgotten. That your devices are being remembered at all is
          noted until your account is deleted.
        </li>
        <li>Notifications are deleted after 90 days.</li>
        <li>
          The history of syncs with connected services is deleted after 30 days.
          The latest sync for each service is kept.
        </li>
        <li>
          When someone likes something of yours and you get emails about likes,
          Kamille keeps a record of who liked what, so that it emails you only
          once. It stays until one of the two accounts is deleted, even if the
          like is taken back. The same kind of record for comments does not say
          which comment, and is deleted after about two days.
        </li>
        <li>
          Kamille keeps records of background jobs, such as sending your changes
          to Todoist. Each queue keeps up to 100 successful and 200 failed jobs.
          These records can include your account ID and error details. Each day
          Kamille removes records of successful jobs older than 7 days and
          failed jobs older than 30 days. It also clears queue events older than
          7 days. These events can include job results and error messages. Newer
          jobs may push these records out sooner.
        </li>
        <li>
          Spotify data is deleted after 30 days, unless we change that setting.
          It is never kept more than 183 days.
        </li>
        <li>
          Counts of how Kamille is used, response times and records of errors
          that we keep in our database do not say which account they came from.
          They are deleted after 30 to 90 days.
        </li>
        <li>
          A log of which tasks changed and when, without what they say, is
          deleted after 100 days. When the iPhone app, which is not released
          yet, saves something, Kamille keeps a record of the request so that it
          is not saved twice. It does not contain what you saved, and is deleted
          after 31 days. For what an AI app adds or changes, Kamille keeps such
          a record for 30 days. That one can name a film or show.
        </li>
        <li>
          A meal photo that was uploaded but never attached to a meal is erased
          by a daily cleanup.
        </li>
        <li>
          Reports have no end date. They stay until the account of the person
          they are about is deleted.
        </li>
        <li>
          AI connector tokens stop working after 90 days without use. Access
          that an AI app signs in for lasts an hour at a time and is renewed
          while you allow it.
        </li>
        <li>
          To slow down guessing, wrong passwords are counted for each email
          address and network for a day after the last try. Networks you signed
          in from or reset your password on are remembered for 30 days, so that
          someone else&apos;s guesses do not hold you up. We store both only as
          a code (hash), never the address itself.
        </li>
      </ul>

      <h2 id="downloading-your-data">Downloading your data</h2>
      <p>
        In Settings, under Account, choose Download my data. You get a zip file
        with your account settings, tasks, food log, workouts and measurements,
        and your meal and progress photos if you want them. Kamille builds the
        file while you download it and keeps no copy. The link works once, for
        two minutes, and only while you are signed in to your account.
      </p>
      <p>
        The file does not hold everything yet: books, films, recipes, social
        posts and most data from connected services are missing. It never holds
        passwords or keys, or anything that other people wrote. Data from
        Strava, Spotify, Google Calendar and Apple Health is left out, because
        you can get it from those services. Ask us for a copy of anything else.
      </p>

      <h2 id="deleting-your-account">Deleting your account</h2>
      <p>
        In Settings, under Account, choose Delete account. You type your
        username and your password. If you have no password and your sign-in is
        no longer recent, use the email link to set a password and sign in
        again. Deleting cannot be undone. The only administrator cannot delete
        their account until there is another one. You can{" "}
        <a href="#downloading-your-data">download your data</a> first.
      </p>
      <p>When you delete your account, Kamille:</p>
      <ul>
        <li>
          Stops every AI connector token and app access at once, and disconnects
          the services you connected. It asks Strava, Whoop, Todoist, Hardcover
          and GitHub to remove its access, and Apple to end Sign in with Apple
          if you used it. Spotify and Hevy have no way to do that, so Kamille
          only deletes its copy of their keys. For Google Calendar, Kamille also
          only deletes its keys: asking Google to remove access could affect a
          previous Google sign-in grant. A service that does not answer within a
          few seconds is skipped so your deletion is not held up; Kamille&apos;s
          copy of its keys is deleted anyway.
        </li>
        <li>
          Erases your profile, sign-ins (you are signed out everywhere),
          activities, workouts, measurements, food log, tasks, books, films,
          everything copied from connected services, friends, likes and comments
          (including those on other people&apos;s activities), notifications,
          settings, the people you blocked and reports about you, including
          anything that was only marked as deleted.
        </li>
        <li>
          Erases your files from storage, in every size Kamille made of them:
          profile pictures, progress photos, meal photos, your photos of foods,
          Strava photos and everything else stored for you. This happens shortly
          after the rest, usually within an hour. If storage is unavailable,
          Kamille keeps trying until they are gone.
        </li>
        <li>
          Sends one email to your address to confirm the deletion, if that
          address was confirmed.
        </li>
      </ul>
      <p>Some things stay:</p>
      <ul>
        <li>
          <strong>Shared book covers.</strong> A book&apos;s cover is stored
          once for everyone who has that book. If you were the first to add a
          book, its cover stays for the others, no longer linked to you.
        </li>
        <li>
          <strong>Other people&apos;s notifications</strong> about your likes,
          comments or friend requests stay in their inbox, shown as from
          &quot;Someone&quot;, until they expire after 90 days.
        </li>
        <li>
          <strong>Reports you sent</strong> about other people stay, with your
          note, but no longer say that they came from you.
        </li>
        <li>
          <strong>Connected services.</strong> Your data on Strava, Whoop,
          Spotify and the other services is not touched, and anything Kamille
          wrote to Todoist, Hardcover or Hevy stays there. Remove Kamille from
          Spotify&apos;s list of connected apps, from your installed apps on
          GitHub and from the third-party connections in your Google Account,
          and delete the Hevy API key in Hevy yourself. If a service could not
          be reached during the deletion, remove Kamille in its settings.
        </li>
        <li>
          <strong>Copies outside the database.</strong> Emails already sent, and
          server logs and monitoring data kept by the services above.
        </li>
        <li>
          <strong>Records of background jobs</strong> that include your account
          ID follow the same daily cleanup after you delete your account. See{" "}
          <a href="#how-long">How long we keep things</a>.
        </li>
        <li>
          <strong>One backup.</strong> We make no regular backups of the
          database. One copy, made on December 9, 2026, is kept until January 8,
          2027. If you had data in Kamille by then and delete your account
          before the copy is gone, your data stays in the copy until that day.
        </li>
      </ul>

      <h2>Changes to this policy</h2>
      <p>
        When this policy changes, we update this page and the date at the top.
        See also the <TermsLink>Terms</TermsLink>.
      </p>

      <h2>Contact</h2>
      <p>
        Write to <ContactEmail /> with any question about your data.
      </p>
    </>
  );
}
