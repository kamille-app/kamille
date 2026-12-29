import { ContactEmail, PrivacyLink } from "./LegalPage";

/** The terms of use. Change `LEGAL_LAST_UPDATED` when this text changes. */
export function TermsOfUse() {
  return (
    <>
      <p>
        These terms cover your use of Kamille at kamille.app. By creating an
        account or using Kamille, you agree to them. The{" "}
        <PrivacyLink>Privacy Policy</PrivacyLink> explains what happens to your
        data.
      </p>

      <h2>What Kamille is</h2>
      <p>
        Kamille is a web app for keeping track of your training, food, health,
        tasks, books, films and music in one place. It can copy data from
        services you connect, such as Strava, Whoop, Hevy, Todoist, Spotify,
        Hardcover, GitHub and Google Calendar. You can share parts of it with
        friends.
      </p>

      <h2>Your account</h2>
      <ul>
        <li>Use an email address that is yours and that you can read.</li>
        <li>
          Keep your password to yourself. You are responsible for what is done
          with your account.
        </li>
        <li>
          If you think someone else is using your account, change your password
          and write to <ContactEmail />. Changing it signs you out everywhere
          else.
        </li>
      </ul>

      <h2>Your content stays yours</h2>
      <p>
        You own what you add to Kamille: your workouts, meals, photos, notes,
        reviews and everything else. You allow Kamille to store, process and
        show it only as needed to run the service. That includes showing it to
        the people you choose to share it with, and sending it to the services
        and AI apps you connect.
      </p>

      <h2>Acceptable use</h2>
      <p>Please don&apos;t:</p>
      <ul>
        <li>break the law, or help someone else do so, using Kamille;</li>
        <li>harass, threaten or impersonate anyone;</li>
        <li>post content you have no right to share;</li>
        <li>
          try to get into other people&apos;s accounts or data, or test
          Kamille&apos;s security without our permission;
        </li>
        <li>
          overload or disrupt Kamille, or get around its limits. Connecting AI
          apps through Settings is fine.
        </li>
      </ul>
      <p>
        You can block or report a person in Kamille, and report a post or a
        comment.
      </p>

      <h2>Connected services have their own terms</h2>
      <p>
        Strava, Whoop, Hevy, Todoist, Spotify, Hardcover, GitHub, Google
        Calendar and any AI app you connect are run by other companies. Their
        own terms and privacy policies apply to your use of them. When you
        connect one, you allow Kamille to read from it and, where the Privacy
        Policy says so, write to it on your behalf. These services can change or
        stop what they offer, and parts of Kamille may stop working when they
        do.
      </p>

      <h2>Not medical advice</h2>
      <p>
        Kamille shows numbers and summaries. It is not a doctor, dietitian or
        coach, and nothing in it is medical advice.
      </p>
      <ul>
        <li>
          Nutrition targets and energy estimates are calculated from what you
          enter and from your logs. They can be wrong.
        </li>
        <li>
          Training, sleep and health data from apps and devices can be
          inaccurate.
        </li>
      </ul>
      <p>
        Don&apos;t use Kamille to diagnose or treat any condition. Talk to a
        doctor or another qualified professional before you make changes to your
        diet, training or health.
      </p>

      <h2>Provided as is</h2>
      <p>
        Kamille is provided as is, without any promise that it will always be
        available, error-free or keep your data safe from loss. Keep your own
        copies of anything important. We may change, pause or stop Kamille or
        any part of it.
      </p>

      <h2>Ending your account</h2>
      <p>
        You can stop using Kamille at any time, and delete your account yourself
        in Settings, under Account. Deleting cannot be undone. The Privacy
        Policy explains what is erased and what stays. If an account breaks
        these terms or harms Kamille or other people, we may remove comments,
        make posts private, or delete the account.
      </p>

      <h2>Changes to these terms</h2>
      <p>
        We may update these terms. When we do, we change this page and the date
        at the top. If you keep using Kamille after a change, the new terms
        apply.
      </p>

      <h2>Contact</h2>
      <p>
        Questions about these terms go to <ContactEmail />.
      </p>
    </>
  );
}
